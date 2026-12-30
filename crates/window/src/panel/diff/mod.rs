//! The diff of many files in one virtual list. It knows nothing of a pull request: the owner gives the
//! files and the places of its notes, draws the notes and hears the events.
//!
//! The work on a file (its lines, its colors) runs one time, on the background pool. A frame builds only
//! the rows on screen. Only the files that come near the screen get their colors, so a diff of a whole repository
//! keeps the colors of the files that the user saw.

mod draw;
mod file;
mod rows;

pub use file::File;
pub use rows::Spot;

use file::Colors;
use protocol::{DiffSide, FileDiff, FileStatus};
use rows::{Name, Row};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};
use ui::{Design, code::Painter, prelude::*};

/// The pixels that the list draws above and below the visible part.
const OVERDRAW: f32 = 400.;
/// The lines that stay visible above a line that the view goes to.
const ABOVE: usize = 5;
/// The heads of the files.
const HEAD: f32 = 32.;
/// The lines that the diff does not show.
const GAP: f32 = 30.;

/// The letter of a file in a list of changes.
pub fn change_of(status: FileStatus) -> FileChange {
    match status {
        FileStatus::Added => FileChange::Added,
        FileStatus::Modified => FileChange::Modified,
        FileStatus::Deleted => FileChange::Deleted,
        FileStatus::Renamed => FileChange::Renamed,
    }
}

/// Something of the owner that the list shows.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub key: SharedString,
    /// `None` for a note that is on no line.
    pub spot: Option<Spot>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DiffEvent {
    /// The user wants to write on this line.
    Write(Spot),
    Read {
        path: SharedString,
        read: bool,
    },
    /// The owner answers with `unfold`.
    Unfold {
        path: SharedString,
        block: u32,
    },
    /// The user takes a block out of its file. `line` is its first line in the file after the change.
    Revert {
        path: SharedString,
        line: u32,
        context: SharedString,
    },
    /// The files are in the list.
    Loaded,
}

type DrawNote = Rc<dyn Fn(&SharedString, &mut Window, &mut App) -> AnyElement>;

pub struct DiffView {
    files: Vec<Arc<File>>,
    colors: Vec<Option<Colors>>,
    /// The files whose colors are on their way or here.
    asked: Vec<bool>,
    /// Changes with the files and the look, so the colors of a file before arrive nowhere.
    generation: u64,
    names: HashMap<SharedString, Name>,
    keys: Vec<SharedString>,
    notes: Vec<(Name, Spot)>,
    folded: HashSet<SharedString>,
    read: Option<HashSet<SharedString>>,
    rows: Vec<Row>,
    /// The row of the head of each file.
    heads: Vec<usize>,
    list: ListState,
    cursor: Option<Row>,
    /// The file and the line to show when the files arrive.
    wanted: Option<(SharedString, Option<u32>)>,
    can_write: bool,
    /// Each block of changed lines has a head with a button that takes it out of its file.
    can_revert: bool,
    /// One file at a time, without its head: the owner shows its name.
    alone: bool,
    /// The file that shows when there are many and `alone` keeps one.
    shown: Option<SharedString>,
    draw: DrawNote,
    look: Look,
    focus: FocusHandle,
    _files: Task<()>,
    _look: Subscription,
}

impl EventEmitter<DiffEvent> for DiffView {}

impl DiffView {
    pub fn new(
        draw: impl Fn(&SharedString, &mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| Self {
            files: Vec::new(),
            colors: Vec::new(),
            asked: Vec::new(),
            generation: 0,
            names: HashMap::new(),
            keys: Vec::new(),
            notes: Vec::new(),
            folded: HashSet::new(),
            read: None,
            rows: Vec::new(),
            heads: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(OVERDRAW)),
            cursor: None,
            wanted: None,
            can_write: false,
            can_revert: false,
            alone: false,
            shown: None,
            draw: Rc::new(draw),
            look: Design::global(cx).look,
            focus: cx.focus_handle(),
            _files: Task::ready(()),
            _look: cx.observe_global::<Design>(|this: &mut Self, cx| {
                let look = Design::global(cx).look;
                if std::mem::replace(&mut this.look, look) != look {
                    this.forget_colors();
                    cx.notify();
                }
            }),
        })
    }

    /// The user can write a note on a line.
    pub fn can_write(&mut self, can_write: bool) {
        self.can_write = can_write;
    }

    pub fn set_alone(&mut self, alone: bool) {
        self.alone = alone;
    }

    pub fn can_revert(&mut self, can_revert: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.can_revert, can_revert) != can_revert {
            self.refresh(cx);
        }
    }

    pub fn set_files(&mut self, files: Vec<FileDiff>, cx: &mut Context<Self>) {
        let files =
            cx.background_spawn(
                async move { files.into_iter().map(|file| Arc::new(File::new(file))).collect::<Vec<_>>() },
            );
        self._files = cx.spawn(async move |this, cx| {
            let files = files.await;
            let _ = this.update(cx, |this, cx| {
                let same = this.files.first().map(|file| &file.path) == files.first().map(|file| &file.path);
                if this.alone && !same {
                    this.rows.clear();
                    this.list.reset(0);
                }
                this.files = files;
                this.forget_colors();
                this.refresh(cx);
                cx.emit(DiffEvent::Loaded);
                if let Some((path, line)) = this.wanted.take() {
                    this.reveal(&path, line, cx);
                }
            });
        });
    }

    pub fn files(&self) -> &[Arc<File>] {
        &self.files
    }

    fn forget_colors(&mut self) {
        self.colors = vec![None; self.files.len()];
        self.asked = vec![false; self.files.len()];
        self.generation += 1;
    }

    /// Asks the colors of the files that have rows on screen or in the part that the list draws around it.
    fn paint_near(&mut self, window: &Window, cx: &mut Context<Self>) {
        let top = self.list.logical_scroll_top().item_ix.min(self.rows.len());
        let shown = ((window.viewport_size().height.as_f32() + 2. * OVERDRAW) / size::CODE_LINE).ceil() as usize;
        let mut wanted: Vec<usize> = self.rows[top..(top + shown).min(self.rows.len())]
            .iter()
            .filter_map(|row| match *row {
                Row::File(file) | Row::Gap { file, .. } | Row::Line { file, .. } => Some(file as usize),
                _ => None,
            })
            .filter(|file| self.asked.get(*file) == Some(&false))
            .collect();
        wanted.dedup();
        if !wanted.is_empty() {
            self.paint(wanted, cx);
        }
    }

    fn paint(&mut self, files: Vec<usize>, cx: &mut Context<Self>) {
        let theme = Design::global(cx).syntax.clone();
        files.iter().for_each(|index| self.asked[*index] = true);
        let files: Vec<_> =
            files.into_iter().filter_map(|index| Some((index, self.files.get(index)?.clone()))).collect();
        let (sender, receiver) = async_channel::unbounded();
        cx.background_spawn(async move {
            let mut painter = Painter::new(theme);
            for (index, file) in files {
                if sender.try_send((index, file.paint(&mut painter))).is_err() {
                    return;
                }
            }
        })
        .detach();
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            while let Ok(first) = receiver.recv().await {
                let current = this.update(cx, |this, cx| {
                    if this.generation != generation {
                        return false;
                    }
                    for (index, colors) in std::iter::once(first).chain(std::iter::from_fn(|| receiver.try_recv().ok()))
                    {
                        if let Some(place) = this.colors.get_mut(index) {
                            *place = Some(colors);
                        }
                    }
                    cx.notify();
                    true
                });
                if !current.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    fn name(&mut self, key: &SharedString) -> Name {
        *self.names.entry(key.clone()).or_insert_with(|| {
            self.keys.push(key.clone());
            self.keys.len() as Name - 1
        })
    }

    fn key(&self, name: Name) -> SharedString {
        self.keys.get(name as usize).cloned().unwrap_or_default()
    }

    pub fn set_notes(&mut self, notes: Vec<Note>, cx: &mut Context<Self>) {
        self.notes = notes.into_iter().filter_map(|note| Some((self.name(&note.key), note.spot?))).collect();
        self.refresh(cx);
    }

    /// Shows this file only. The owner shows its name and goes from one to the other.
    pub fn show_alone(&mut self, path: &SharedString, cx: &mut Context<Self>) {
        self.alone = true;
        if self.shown.as_ref() == Some(path) {
            return;
        }
        self.shown = Some(path.clone());
        self.cursor = None;
        self.rows.clear();
        self.list.reset(0);
        self.refresh(cx);
    }

    /// The lines around a place, with their colors when they are here.
    pub fn around(&mut self, spot: &Spot, before: usize, after: usize, cx: &mut Context<Self>) -> Vec<ExcerptLine> {
        let Some((index, block, line, count)) = rows::find(&self.files, spot) else { return Vec::new() };
        let index = index as usize;
        if self.asked.get(index) == Some(&false) {
            self.paint(vec![index], cx);
        }
        let colors = self.colors.get(index).and_then(Option::as_ref).and_then(|colors| colors.get(block as usize));
        let lines = line.saturating_sub(before)..count.min(line + 1 + after);
        let lines = lines.filter_map(|at| {
            let content = self.files.get(index)?.line(block, at as u32)?;
            Some(ExcerptLine {
                number: content.new.or(content.old),
                kind: content.kind(),
                text: content.text.clone(),
                runs: colors.and_then(|colors| colors.get(at).cloned()),
                here: at == line,
            })
        });
        lines.collect()
    }

    /// The files that the user read are folded. `None` hides the mark.
    pub fn set_read(&mut self, read: Option<HashSet<SharedString>>, cx: &mut Context<Self>) {
        if self.read == read {
            return;
        }
        let before = self.read.take().unwrap_or_default();
        let now = read.clone().unwrap_or_default();
        self.folded.extend(now.difference(&before).cloned());
        for path in before.difference(&now) {
            self.folded.remove(path);
        }
        self.read = read;
        self.refresh(cx);
    }

    /// The lines of a gap come from the file after the change.
    pub fn unfold(&mut self, path: &str, block: u32, text: &str, cx: &mut Context<Self>) {
        let Some(index) = self.files.iter().position(|file| file.path == path) else { return };
        Arc::make_mut(&mut self.files[index]).unfold(block, text);
        self.colors[index] = None;
        self.paint_one(index, cx);
        self.refresh(cx);
    }

    /// Leaves the colors that are on their way to the other files.
    fn paint_one(&mut self, index: usize, cx: &mut Context<Self>) {
        let theme = Design::global(cx).syntax.clone();
        let file = self.files[index].clone();
        let colors = cx.background_spawn({
            let file = file.clone();
            async move { file.paint(&mut Painter::new(theme)) }
        });
        cx.spawn(async move |this, cx| {
            let colors = colors.await;
            let _ = this.update(cx, |this, cx| {
                if this.files.get(index).is_some_and(|now| Arc::ptr_eq(now, &file)) {
                    this.colors[index] = Some(colors);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Computes the rows again and gives the list only the part that changed.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let only = self.shown.as_ref().filter(|_| self.alone);
        let rows = rows::all(&self.files, &self.notes, |file| match (self.alone, only) {
            (true, Some(only)) => self.files.get(file as usize).is_none_or(|file| file.path != *only),
            (true, None) => false,
            (false, _) => self.is_folded(file),
        });
        let rows = match (self.can_revert, self.alone) {
            (_, true) => rows.into_iter().filter(|row| !matches!(row, Row::File(_))).collect(),
            (true, false) => rows::with_heads(rows, &self.files),
            (false, false) => rows,
        };
        if let Some((range, count)) = rows::changed(&self.rows, &rows) {
            // A splice at the start of an empty list moves the view to its end.
            if self.rows.is_empty() {
                self.list.reset(count)
            } else {
                self.list.splice(range, count)
            }
            // The bar needs a height for the rows that were never on screen.
            let _ = self.list.clone().with_uniform_item_height(px(size::CODE_LINE));
            self.rows = rows;
            let heads = self.rows.iter().enumerate().filter(|(_, row)| matches!(row, Row::File(_)));
            self.heads = heads.map(|(index, _)| index).collect();
        }
        cx.notify();
    }

    fn is_folded(&self, file: u32) -> bool {
        self.files.get(file as usize).is_some_and(|file| self.folded.contains(&file.path))
    }

    fn fold(&mut self, file: u32, folded: bool, cx: &mut Context<Self>) {
        let Some(path) = self.files.get(file as usize).map(|file| file.path.clone()) else { return };
        let is_above = self.heads.get(file as usize).is_some_and(|head| *head < self.list.logical_scroll_top().item_ix);
        if folded {
            self.folded.insert(path)
        } else {
            self.folded.remove(&path)
        };
        self.refresh(cx);
        if folded && is_above {
            self.go_to_head(file);
        }
    }

    fn go_to_head(&self, file: u32) {
        if let Some(head) = self.heads.get(file as usize) {
            self.list.scroll_to(ListOffset { item_ix: *head, offset_in_item: px(0.) });
        }
    }

    fn mark_read(&mut self, file: u32, read: bool, cx: &mut Context<Self>) {
        let Some(path) = self.files.get(file as usize).map(|file| file.path.clone()) else { return };
        self.fold(file, read, cx);
        cx.emit(DiffEvent::Read { path, read });
    }

    /// Shows a file, at a line if there is one.
    pub fn reveal(&mut self, path: &str, line: Option<u32>, cx: &mut Context<Self>) {
        if self.files.is_empty() {
            self.wanted = Some((path.to_string().into(), line));
            return;
        }
        let Some(file) = self.files.iter().position(|file| file.path == path).map(|file| file as u32) else { return };
        if self.alone {
            self.show_alone(&path.to_string().into(), cx);
        }
        let Some(line) = line else {
            self.go_to_head(file);
            return cx.notify();
        };
        if !self.alone {
            self.fold(file, false, cx);
        }
        let Some(row) = rows::row_of(&self.rows, &self.files, file, line) else {
            self.go_to_head(file);
            return cx.notify();
        };
        self.cursor = self.rows.get(row).copied();
        let head = self.heads.get(file as usize).copied().unwrap_or_default();
        self.list.scroll_to(ListOffset { item_ix: row.saturating_sub(ABOVE).max(head), offset_in_item: px(0.) });
        cx.notify();
    }

    /// The text of a line that is in the list.
    pub fn text_at(&self, spot: &Spot) -> Option<SharedString> {
        let (file, block, line) = rows::find(&self.files, spot).map(|(file, block, line, _)| (file, block, line))?;
        self.files.get(file as usize)?.line(block, line as u32).map(|line| line.text.clone())
    }

    fn spot(&self, row: Row) -> Option<Spot> {
        let Row::Line { file, block, line } = row else { return None };
        let file = self.files.get(file as usize)?;
        let line = file.line(block, line)?;
        let (side, line) = match (line.old, line.new) {
            (_, Some(new)) => (DiffSide::New, new),
            (Some(old), None) => (DiffSide::Old, old),
            (None, None) => return None,
        };
        Some(Spot { path: file.path.clone(), side, line })
    }

    fn write(&mut self, row: Row, cx: &mut Context<Self>) {
        if let Some(spot) = self.spot(row).filter(|_| self.can_write) {
            cx.emit(DiffEvent::Write(spot));
        }
    }

    fn open_gap(&mut self, file: u32, block: u32, cx: &mut Context<Self>) {
        if let Some(file) = self.files.get(file as usize) {
            cx.emit(DiffEvent::Unfold { path: file.path.clone(), block });
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if !self.focus.is_focused(window) || modifiers.control || modifiers.platform {
            return;
        }
        let page = (f32::from(self.list.viewport_bounds().size.height) / size::CODE_LINE) as isize - 2;
        match event.keystroke.key.as_str() {
            "down" if modifiers.alt => self.next_note(true, cx),
            "up" if modifiers.alt => self.next_note(false, cx),
            "down" => self.move_cursor(1, cx),
            "up" => self.move_cursor(-1, cx),
            "pagedown" => self.move_cursor(page.max(1), cx),
            "pageup" => self.move_cursor(-page.max(1), cx),
            "home" => self.move_cursor(isize::MIN / 2, cx),
            "end" => self.move_cursor(isize::MAX / 2, cx),
            "enter" => match self.cursor {
                Some(row @ Row::Line { .. }) => self.write(row, cx),
                Some(Row::Gap { file, block }) => self.open_gap(file, block, cx),
                Some(Row::File(file)) => self.fold(file, !self.is_folded(file), cx),
                _ => return,
            },
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Moves by rows that take the cursor, from the cursor or from the top of the screen.
    fn move_cursor(&mut self, by: isize, cx: &mut Context<Self>) {
        let from = self.cursor.and_then(|cursor| self.rows.iter().position(|row| *row == cursor));
        let top = self.list.logical_scroll_top().item_ix;
        let Some(from) = from.or(top.checked_sub(1)).or(Some(0)).filter(|_| !self.rows.is_empty()) else { return };
        let target = from.saturating_add_signed(by).min(self.rows.len() - 1);
        let stop = |(_, row): &(usize, &Row)| row.takes_cursor();
        let below = || self.rows.iter().enumerate().skip(target).find(stop);
        let above = || self.rows.iter().enumerate().take(target + 1).rev().find(stop);
        let found = if by > 0 { below().or_else(above) } else { above().or_else(below) };
        let Some((index, row)) = found.map(|(index, row)| (index, *row)) else { return };
        self.cursor = Some(row);
        // The head of the file covers the first row of the screen.
        if index <= top + 1 {
            self.list.scroll_to(ListOffset { item_ix: index.saturating_sub(2), offset_in_item: px(0.) });
        } else {
            self.list.scroll_to_reveal_item(index);
        }
        cx.notify();
    }

    fn next_note(&mut self, down: bool, cx: &mut Context<Self>) {
        let here = self.cursor.and_then(|cursor| self.rows.iter().position(|row| *row == cursor)).unwrap_or(0);
        let is_note = |(_, row): &(usize, &Row)| matches!(row, Row::Note(_));
        let note = if down {
            self.rows.iter().enumerate().skip(here + 2).find(is_note)
        } else {
            self.rows.iter().enumerate().take(here).rev().find(is_note)
        };
        let Some(note) = note.map(|(index, _)| index) else { return };
        self.cursor = self.rows[..note].iter().rev().find(|row| row.takes_cursor()).copied();
        self.list.scroll_to(ListOffset { item_ix: note.saturating_sub(ABOVE), offset_in_item: px(0.) });
        cx.notify();
    }

    /// The file whose head stays at the top of the list.
    fn file_at_top(&self) -> Option<u32> {
        let item = self.list.logical_scroll_top().item_ix;
        self.heads.partition_point(|head| *head <= item).checked_sub(1).map(|file| file as u32)
    }
}

impl Focusable for DiffView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiffView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.diff").entered();
        self.paint_near(window, cx);
        self.view(window, cx)
    }
}
