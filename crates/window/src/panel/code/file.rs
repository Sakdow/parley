//! A file in an editor: what is on the disk, what the user writes, and what happens when both change.

mod ask;
mod conflict;
pub mod drafts;
mod draw;
mod language;
mod marks;
mod names;
mod preview;
mod run;

use super::{Scope, Wish, debug::Breakpoints, text, tree::Key};
use crate::{
    client::{Ask as _, Client, News},
    words,
};
use ask::{GoLine, Rename};
use conflict::Conflict;
use drafts::{Draft, Drafts};
use gpui_kit::component::input::{
    EditorState, GutterColumn, GutterDecoration, GutterDecorationCollection, InputEditsEvent, InputEvent, Rope,
    RopeExt as _,
};
use language::Card;
use marks::Marks;
pub use preview::has_text;
use protocol::{
    BlameLine, Command, FileText, Fix, ImageInfo, Live, Problem, Query, Refusal, RefusalCode, Reply, RepoId, Symbol,
    TestCase, TextEdit,
};
use run::Failure;
use std::{ops::Range, rc::Rc, time::Duration};
use ui::{Design, code::language_of, prelude::*};

/// Claude writes a file many times in a row. One question is enough.
const PAUSE: Duration = Duration::from_millis(60);
/// The height of an editor before its first frame, to put the wanted line near the top third.
const FIRST: Pixels = px(640.);
/// The author of a line shows when the cursor rests on it.
const REST: Duration = Duration::from_millis(450);

pub enum State {
    Loading,
    Ready,
    Image(ImageInfo),
    Binary,
    TooLarge,
    Missing,
    Failed(Refusal),
}

/// The two faces of a text that makes something to look at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Preview,
    Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Saving {
    No,
    Now,
    /// The user asked again before the end.
    Again,
}

/// The state or the save mark changed, so the header draws again.
pub struct Changed;

/// The list of the fixes of a problem.
struct Fixes {
    at: Point<Pixels>,
    problem: Problem,
    fixes: Vec<Fix>,
    chosen: usize,
}

type After = Box<dyn FnOnce(&mut FileView, &mut Window, &mut Context<FileView>)>;

pub struct FileView {
    scope: Rc<Scope>,
    pub repo: RepoId,
    pub path: String,
    pub state: State,
    editor: Entity<EditorState>,
    /// The face that the user wants, if the file has two.
    way: Way,
    picture: Entity<Picture>,
    sheet: Option<preview::Sheet>,
    /// The text on the disk and its hash, as this view knows them.
    saved: Rope,
    base: String,
    dirty: bool,
    saving: Saving,
    after_save: Option<After>,
    /// Gets the result of the save that comes before the end of the app.
    last: Option<async_channel::Sender<Result<(), Refusal>>>,
    conflict: Option<Conflict>,
    /// The place to show when the text arrives.
    wanted: Option<(u32, u32)>,
    strip: GutterDecorationCollection,
    marks: Rc<Marks>,
    tests: Vec<TestCase>,
    names: Vec<Symbol>,
    /// The line of the test that the user started here.
    ran: Option<u32>,
    failure: Option<Failure>,
    blame: Vec<BlameLine>,
    /// The row whose author shows.
    rest: Option<usize>,
    row: usize,
    scroll: Point<Pixels>,
    /// The keyboard, while there is no editor to have it.
    focus: FocusHandle,
    card: Option<Card>,
    rename: Option<Rename>,
    line: Option<GoLine>,
    fixes: Option<Fixes>,
    /// The right click beside a number: where it was, and the line.
    menu: Option<(Point<Pixels>, u32)>,
    asking: Task<()>,
    testing: Task<()>,
    naming: Task<()>,
    hiding: Task<()>,
    writing: Task<()>,
    resting: Task<()>,
    thinking: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Wish> for FileView {}
impl EventEmitter<Changed> for FileView {}

impl FileView {
    pub fn new(scope: Rc<Scope>, (repo, path): Key, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let breakpoints = Breakpoints::global(cx);
            let marks = Rc::new(Marks::new(repo.clone(), path.clone()));
            let (editor, strip) = Self::editor(&repo, &path, &marks, window, cx);
            let picture = cx.new(|cx| Picture::new(words::file_name(&path).to_string(), cx));
            let subscriptions = vec![
                cx.subscribe_in(&client, window, Self::hear),
                cx.subscribe(&picture, |_, _, _: &PictureChanged, cx| {
                    cx.emit(Changed);
                    cx.notify();
                }),
                cx.subscribe_in(&editor, window, |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.changed(cx),
                    InputEvent::Blur => drop(this.forget(cx)),
                    _ => {}
                }),
                cx.subscribe(&editor, Self::shift),
                cx.observe_in(&editor, window, Self::moved),
                cx.observe(&breakpoints, |this: &mut Self, _, cx| this.mark(cx)),
                cx.observe_global::<Design>(|this, cx| {
                    let ranges = this.strip.get_ranges(cx);
                    this.color_strip(ranges, cx);
                }),
                cx.on_release(|this, cx| {
                    if this.dirty {
                        let (text, base) = (this.editor.read(cx).text().clone(), this.base.clone());
                        let draft = Draft { text, base, page: this.scope.page.clone() };
                        Drafts::keep(this.key(), draft, cx);
                    }
                }),
            ];
            let mut this = Self {
                scope,
                repo,
                path,
                state: State::Loading,
                editor,
                way: Way::Preview,
                picture,
                sheet: None,
                saved: Rope::new(),
                base: String::new(),
                dirty: false,
                saving: Saving::No,
                after_save: None,
                last: None,
                conflict: None,
                wanted: None,
                strip,
                marks,
                tests: Vec::new(),
                names: Vec::new(),
                ran: None,
                failure: None,
                blame: Vec::new(),
                rest: None,
                row: 0,
                scroll: Point::default(),
                focus: cx.focus_handle(),
                card: None,
                rename: None,
                line: None,
                fixes: None,
                menu: None,
                asking: Task::ready(()),
                testing: Task::ready(()),
                naming: Task::ready(()),
                hiding: Task::ready(()),
                writing: Task::ready(()),
                resting: Task::ready(()),
                thinking: Task::ready(()),
                _subscriptions: subscriptions,
            };
            Drafts::watch(cx.weak_entity(), window.window_handle(), cx);
            this.check(Duration::ZERO, window, cx);
            this
        })
    }

    fn editor(
        repo: &RepoId,
        path: &str,
        marks: &Rc<Marks>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<EditorState>, GutterDecorationCollection) {
        let view = cx.weak_entity();
        let (repo, path) = (repo.clone(), path.to_string());
        let language = language_of(&path);
        let order =
            [GutterColumn::FoldIcons, GutterColumn::LineNumbers, GutterColumn::Icons, GutterColumn::Decorations];
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .language(language)
                .soft_wrap(false)
                .folding(true)
                .indent_guides(false)
                .scroll_beyond_last_line(Some(6))
                .gutter_order(order);
            language::install(&mut editor, view, repo, path);
            ui::code::color(&mut editor, cx);
            editor
        });
        let strip = editor.update(cx, |editor, cx| {
            editor.create_line_decorations_collection(marks.clone(), cx);
            editor.create_gutter_decorations_collection(Vec::new(), cx)
        });
        (editor, strip)
    }

    pub fn key(&self) -> Key {
        (self.repo.clone(), self.path.clone())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn is_saving(&self) -> bool {
        self.saving != Saving::No
    }

    /// The place of the cursor, from 1.
    pub fn place(&self, cx: &App) -> (u32, u32) {
        let editor = self.editor.read(cx);
        self.wanted.unwrap_or_else(|| text::place(editor.text(), editor.cursor()))
    }

    fn hear(&mut self, _: &Entity<Client>, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Loaded => self.check(Duration::ZERO, window, cx),
            News::Live(live) => match &**live {
                Live::FilesChanged { repo, paths } if *repo == self.repo && paths.contains(&self.path) => {
                    self.check(PAUSE, window, cx);
                }
                Live::Problems { repo, path, .. } if *repo == self.repo && *path == self.path => self.underline(cx),
                Live::Test { repo, path, .. } if *repo == self.repo && *path == self.path => self.tested(cx),
                Live::Debug { repo, .. } if *repo == self.repo => self.mark(cx),
                _ => {}
            },
            _ => {}
        }
    }

    fn file(&self) -> Query {
        Query::File { repo: self.repo.clone(), path: self.path.clone(), rev: None }
    }

    /// Reads the file again. The end of a save does it too, so a save that runs is enough.
    fn check(&mut self, wait: Duration, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving != Saving::No {
            return;
        }
        self.asking = cx.spawn_in(window, async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let Ok(answer) = this.update(cx, |this, cx| cx.ask(this.file())) else { return };
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| this.receive(answer, window, cx));
        });
    }

    fn receive(&mut self, answer: Result<Reply, Refusal>, window: &mut Window, cx: &mut Context<Self>) {
        let is_ready = matches!(self.state, State::Ready);
        match answer {
            Ok(Reply::File(file)) if file.binary => self.state = self.without_text(file, cx),
            Ok(Reply::File(file)) => self.take(file, window, cx),
            Ok(_) => return,
            Err(refusal) => match refusal.code {
                RefusalCode::NotFound if is_ready && self.dirty => {
                    self.give_up(None);
                    self.conflict = Some(Conflict::gone());
                }
                RefusalCode::NotFound => self.state = State::Missing,
                RefusalCode::TooLarge => self.state = State::TooLarge,
                _ if !is_ready => self.state = State::Failed(refusal),
                _ => return,
            },
        }
        cx.emit(Changed);
        cx.notify();
    }

    fn take(&mut self, file: FileText, window: &mut Window, cx: &mut Context<Self>) {
        let disk = Rope::from(file.text.as_str());
        if !matches!(self.state, State::Ready) {
            self.state = State::Ready;
            self.editor.update(cx, |editor, cx| editor.set_value(file.text.clone(), window, cx));
            if self.focus.is_focused(window) && self.shows_text() {
                self.editor.update(cx, |editor, cx| editor.focus(window, cx));
            }
            self.settle(disk, file.hash.clone());
            self.restore(&file, window, cx);
        } else if file.hash != self.base {
            let same = *self.editor.read(cx).text() == disk;
            if self.dirty && !same {
                return self.oppose(file, cx);
            }
            self.settle(disk.clone(), file.hash.clone());
            self.patch(&disk, window, cx);
            self.finish(window, cx);
        }
        if !self.dirty {
            self.draw_strip(&file.changed, cx);
        }
        self.blame.clear();
        self.find_tests(cx);
        self.find_names(cx);
        self.underline(cx);
        self.draw_preview(cx);
        if let Some(place) = self.wanted.take() {
            self.reach(place, window, cx);
        }
    }

    /// The text of the editor is the text of the disk.
    fn settle(&mut self, text: Rope, base: String) {
        self.saved = text;
        self.base = base;
        self.dirty = false;
        self.conflict = None;
    }

    /// The text that the user left in a view that closed.
    fn restore(&mut self, file: &FileText, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = Drafts::take(&self.key(), cx) else { return };
        self.patch(&draft.text, window, cx);
        self.dirty = draft.text != self.saved;
        if self.dirty && draft.base != file.hash {
            self.base = draft.base;
            self.oppose(file.clone(), cx);
        }
    }

    /// Goes back to the text of the disk. The user can undo it in the editor.
    pub fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self.saved.clone();
        self.patch(&saved, window, cx);
        cx.emit(Changed);
    }

    /// Changes only what differs, so the cursor and the scroll stay, and the user can undo.
    fn patch(&mut self, to: &Rope, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let Some((old, new)) = text::difference(editor.text(), to) else { return };
            let (cursor, scroll) = (editor.cursor(), editor.scroll_offset());
            let range = lsp_types::Range {
                start: editor.text().offset_to_position(old.start),
                end: editor.text().offset_to_position(old.end),
            };
            let edit = lsp_types::TextEdit { range, new_text: to.slice(new.clone()).to_string() };
            editor.apply_lsp_edits(&vec![edit], window, cx);
            let cursor = match cursor {
                at if at <= old.start => at,
                at if at >= old.end => at - old.end + new.end,
                at => at.min(new.end),
            };
            editor.set_selected_range(cursor..cursor, cx);
            editor.set_scroll_offset(scroll, cx);
        });
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text();
        let dirty = text.len() != self.saved.len() || *text != self.saved;
        self.card = None;
        self.rest = None;
        self.draw_preview(cx);
        if dirty != self.dirty {
            self.dirty = dirty;
            cx.emit(Changed);
        }
        cx.notify();
    }

    /// The breakpoints and the tests follow their lines.
    fn shift(&mut self, _: Entity<EditorState>, event: &InputEditsEvent, cx: &mut Context<Self>) {
        for (edit, _) in event.edits() {
            let by = edit.new_end_position.row as i64 - edit.old_end_position.row as i64;
            if by == 0 {
                continue;
            }
            let from = edit.start_position.row as u32 + 1;
            let breakpoints = Breakpoints::global(cx);
            breakpoints.update(cx, |breakpoints, cx| breakpoints.shift(&self.repo, &self.path, from, by, cx));
            self.marks.shift(from, by);
        }
    }

    /// The editor moved its cursor, scrolled or only blinked.
    fn moved(&mut self, editor: Entity<EditorState>, window: &mut Window, cx: &mut Context<Self>) {
        let editor = editor.read(cx);
        let (row, scroll) = (editor.cursor_position().line as usize, editor.scroll_offset());
        if scroll != self.scroll {
            self.scroll = scroll;
            // The card has the place of its word before the scroll.
            self.card = None;
            self.fixes = None;
        }
        if row != self.row {
            let name = self.name_here();
            self.row = row;
            self.rest = None;
            if self.name_here() != name {
                cx.emit(Changed);
            }
            self.resting = cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(REST).await;
                let Ok(Some(answer)) = this.update(cx, |this, cx| this.author(cx)) else { return };
                let answer = answer.await;
                let _ = this.update(cx, |this, cx| {
                    if let Ok(Reply::Blame(lines)) = answer {
                        this.blame = lines;
                        this.rest = (!this.dirty).then_some(this.row);
                        cx.notify();
                    }
                });
            });
        }
        cx.notify();
    }

    /// Shows the author of the row, or asks for all the authors the first time.
    fn author(&mut self, cx: &mut Context<Self>) -> Option<Task<Result<Reply, Refusal>>> {
        if self.dirty || !matches!(self.state, State::Ready) {
            return None;
        }
        if self.blame.is_empty() {
            return Some(cx.ask(Query::Blame { repo: self.repo.clone(), path: self.path.clone() }));
        }
        self.rest = Some(self.row);
        cx.notify();
        None
    }

    /// Closes what floats over the text. True if something was open.
    pub fn forget(&mut self, cx: &mut Context<Self>) -> bool {
        let card = self.card.take().is_some();
        let fixes = self.fixes.take().is_some();
        let menu = self.menu.take().is_some();
        cx.notify();
        card || fixes || menu
    }

    /// A place is in the text, so the text shows.
    pub fn go_to(&mut self, place: (u32, u32), window: &mut Window, cx: &mut Context<Self>) {
        self.way = Way::Source;
        if matches!(self.state, State::Ready) {
            self.reach(place, window, cx);
        } else {
            self.wanted = Some(place);
        }
    }

    fn reach(&mut self, place: (u32, u32), window: &mut Window, cx: &mut Context<Self>) {
        self.forget(cx);
        self.look_at(place, cx);
        self.editor.update(cx, |editor, cx| editor.focus(window, cx));
    }

    /// Moves the cursor without the keyboard, so a field can do it at each letter.
    fn look_at(&mut self, place: (u32, u32), cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            let at = text::offset(editor.text(), place);
            let row = editor.text().offset_to_point(at).row;
            // A row near an edge of the view needs a scroll too.
            let seen = editor.visible_row_range().is_some_and(|rows| rows.start + 2 <= row && row + 3 < rows.end);
            editor.set_selected_range(at..at, cx);
            if !seen {
                let height =
                    Some(editor.input_bounds().size.height).filter(|height| !height.is_zero()).unwrap_or(FIRST);
                let top = px(row as f32 * size::CODE_LINE) - height * 0.35;
                editor.set_scroll_offset(point(px(0.), -top.max(px(0.))), cx);
            }
        });
    }

    /// The lines that differ from the last commit. A range goes to the start of the next line, or the strip
    /// would leave out an empty last line.
    fn draw_strip(&mut self, changed: &[(u32, u32)], cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text();
        let start = |row: usize| if row < text.lines_len() { text.line_start_offset(row) } else { text.len() };
        let ranges = changed.iter().map(|(from, to)| start(from.saturating_sub(1) as usize)..start(*to as usize));
        let ranges: Vec<Range<usize>> = ranges.collect();
        self.color_strip(ranges, cx);
    }

    fn color_strip(&mut self, ranges: Vec<Range<usize>>, cx: &mut Context<Self>) {
        let color = cx.colors().added;
        self.strip.set(ranges.into_iter().map(|range| GutterDecoration::new(range).with_color(color)).collect(), cx);
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.state, State::Ready) || self.conflict.is_some() {
            return;
        }
        if self.saving != Saving::No {
            self.saving = Saving::Again;
            return;
        }
        if !self.dirty {
            return self.finish(window, cx);
        }
        self.saving = Saving::Now;
        cx.emit(Changed);
        if !cx.replica().settings.format_on_save {
            return self.write(self.base.clone(), window, cx);
        }
        let text = self.editor.read(cx).text().clone();
        let format = Query::Format { repo: self.repo.clone(), path: self.path.clone(), text: text.to_string() };
        let answer = cx.ask(format);
        self.writing = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Ok(Reply::Edits(edits)) = answer
                    && *this.editor.read(cx).text() == text
                {
                    this.edit(&edits, None, window, cx);
                }
                this.write(this.base.clone(), window, cx);
            });
        });
    }

    fn write(&mut self, base: String, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().clone();
        let (repo, path) = self.key();
        self.saving = Saving::Now;
        let write = Command::WriteFile { repo, path, text: text.to_string(), base };
        let done = if self.last.is_some() { cx.attempt(write) } else { cx.command_result(write) };
        self.writing = cx.spawn_in(window, async move |this, cx| {
            let done = done.await;
            let question = match &done {
                Ok(()) => this.update(cx, |this, cx| cx.ask(this.file())).ok(),
                Err(_) => None,
            };
            let answer = match question {
                Some(question) => Some(question.await),
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| this.written(done, &text, answer, window, cx));
        });
    }

    fn written(
        &mut self,
        done: Result<(), Refusal>,
        text: &Rope,
        answer: Option<Result<Reply, Refusal>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let again = self.saving == Saving::Again;
        self.saving = Saving::No;
        match (done, answer) {
            (Ok(()), Some(Ok(Reply::File(file)))) if *text == file.text.as_str() => {
                self.settle(text.clone(), file.hash);
                self.dirty = *self.editor.read(cx).text() != *text;
                self.draw_strip(&file.changed, cx);
                self.blame.clear();
                self.find_tests(cx);
                let breakpoints = Breakpoints::global(cx);
                breakpoints.update(cx, |breakpoints, cx| breakpoints.send(&self.repo, &self.path, cx));
                if again && self.dirty {
                    self.save(window, cx);
                } else {
                    self.finish(window, cx);
                }
            }
            // Another program wrote right after, or the engine refused because the file changed.
            (Ok(()), _) => self.check(Duration::ZERO, window, cx),
            (Err(refusal), _) if refusal.code == RefusalCode::Changed => self.check(Duration::ZERO, window, cx),
            (Err(refusal), _) => {
                self.refuse_name("The file is not saved, so nothing changed", cx);
                self.give_up(Some(refusal));
            }
        }
        cx.emit(Changed);
        cx.notify();
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(last) = self.last.take() {
            let _ = last.try_send(Ok(()));
        }
        if let Some(after) = self.after_save.take() {
            after(self, window, cx);
        }
    }

    /// The text stays here. `None` is a file that changed on the disk.
    fn give_up(&mut self, refusal: Option<Refusal>) {
        self.after_save = None;
        if let (Some(last), Some(refusal)) = (self.last.take(), refusal) {
            let _ = last.try_send(Err(refusal));
        }
    }

    /// Saves before the app quits. A refusal goes to the caller and not to a notification.
    fn save_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<Result<(), Refusal>> {
        let changed = || Err(Refusal { code: RefusalCode::Changed, detail: String::new() });
        if self.conflict.is_some() {
            return Task::ready(changed());
        }
        let (last, saved) = async_channel::bounded(1);
        self.last = Some(last);
        self.save(window, cx);
        cx.background_spawn(async move { saved.recv().await.unwrap_or_else(|_| changed()) })
    }

    /// Changes the text of this file. `old` is the text that each edit must replace.
    pub fn edit(&mut self, edits: &[TextEdit], old: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let mine: Vec<TextEdit> = edits.iter().filter(|edit| edit.path == self.path).cloned().collect();
        self.editor.update(cx, |editor, cx| {
            let rope = editor.text().clone();
            let fits = |range: &Range<usize>| old.is_none_or(|old| rope.slice(range.clone()) == old);
            let edits = text::ranges(&rope, &mine).into_iter().filter(|(range, _)| fits(range));
            let edits = edits.map(|(range, new_text)| lsp_types::TextEdit {
                range: lsp_types::Range {
                    start: rope.offset_to_position(range.start),
                    end: rope.offset_to_position(range.end),
                },
                new_text,
            });
            let (cursor, scroll) = (text::place(&rope, editor.cursor()), editor.scroll_offset());
            editor.apply_lsp_edits(&edits.collect(), window, cx);
            let cursor = text::offset(editor.text(), cursor);
            editor.set_selected_range(cursor..cursor, cx);
            editor.set_scroll_offset(scroll, cx);
        });
    }
}

impl Focusable for FileView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.focused(cx)
    }
}
