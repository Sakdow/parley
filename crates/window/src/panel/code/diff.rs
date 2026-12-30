//! What Claude changed, one file at a time. The view of the lines is the one of the pull requests. This part gives it
//! the file that the user picks and turns its events into wishes.

use super::{
    CodePanel, Scope, Wish,
    changes::{Changes, Since},
    tree::Key,
    waiting,
};
use crate::{
    client::Ask as _,
    panel::diff::{DiffEvent, DiffView, Spot},
    words,
};
use protocol::{Attachment, Command, DiffSide, FileDiff, FileStatus, Query, Reply, RepoId, RevertedBlock};
use std::{rc::Rc, time::Duration};
use ui::prelude::*;

/// The files that the menu lists around the one on the screen. The pager and the tree reach the others.
const LISTED: usize = 40;

/// A changed file in the menu.
struct Entry {
    key: Key,
    added: u32,
    removed: u32,
}

pub struct Diff {
    scope: Rc<Scope>,
    changes: Entity<Changes>,
    view: Entity<DiffView>,
    /// What the view has, to leave it alone when nothing changed.
    shown: Option<FileDiff>,
    entries: Vec<Entry>,
    /// The file that the user picked. Without it, the first one shows.
    one: Option<Key>,
    /// The menu of the files is open.
    picking: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Wish> for Diff {}

impl Diff {
    pub fn new(scope: Rc<Scope>, changes: Entity<Changes>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let view = DiffView::new(|_, _, _| div().into_any_element(), cx);
            view.update(cx, |view, _| {
                view.can_write(scope.can_ask());
                view.set_alone(true);
            });
            let subscriptions = vec![
                cx.observe(&changes, |this: &mut Self, _, cx| this.read(cx)),
                cx.subscribe_in(&view, window, Self::hear),
            ];
            let mut this = Self {
                scope,
                changes,
                view,
                shown: None,
                entries: Vec::new(),
                one: None,
                picking: false,
                _subscriptions: subscriptions,
            };
            this.read(cx);
            this
        })
    }

    /// The changes are new, or the user picked another file.
    fn read(&mut self, cx: &mut Context<Self>) {
        let changes = self.changes.read(cx);
        let entry = |(repo, file): (&RepoId, &FileDiff)| Entry {
            key: (repo.clone(), file.path.clone()),
            added: file.added,
            removed: file.removed,
        };
        self.entries = changes.files().map(entry).collect();
        let shown = changes.files().nth(self.place().0.unwrap_or(0)).map(|(_, file)| file.clone());
        let can_revert = changes.since == Since::Turn && changes.turn.is_some();
        self.view.update(cx, |view, cx| view.can_revert(can_revert, cx));
        if shown != self.shown {
            self.shown.clone_from(&shown);
            self.view.update(cx, |view, cx| view.set_files(shown.into_iter().collect(), cx));
        }
        cx.notify();
    }

    pub fn show(&mut self, file: Option<Key>, cx: &mut Context<Self>) {
        self.picking = false;
        self.one = file.or(self.one.take());
        self.read(cx);
    }

    /// The place of the file on the screen, and the number of files.
    pub fn place(&self) -> (Option<usize>, usize) {
        let picked = self.one.as_ref().and_then(|one| self.entries.iter().position(|entry| entry.key == *one));
        (picked.or((!self.entries.is_empty()).then_some(0)), self.entries.len())
    }

    /// Goes to the file before or after the one on the screen.
    pub fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let at = self.place().0.unwrap_or_default();
        let next = if back { at.saturating_sub(1) } else { at + 1 };
        self.show(self.entries.get(next).map(|entry| entry.key.clone()), cx);
    }

    pub fn current(&self) -> Option<Key> {
        Some(self.entries.get(self.place().0?)?.key.clone())
    }

    /// The view can still show the file before this one when its event comes.
    fn key(&self, path: &str) -> Option<Key> {
        self.current().filter(|(_, shown)| shown == path)
    }

    /// True if the menu of the files was open.
    pub fn close_menu(&mut self) -> bool {
        std::mem::take(&mut self.picking)
    }

    /// The one row over the diff: the file and the menu of the others, its lines, who wrote it, then the pager.
    /// `None` without a change.
    pub fn bar(
        &self,
        lead: Option<Button>,
        end: impl IntoIterator<Item = AnyElement>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let entry = self.entries.get(self.place().0?)?;
        let (repo, path) = &entry.key;
        let who = self.changes.read(cx).writer(repo, path);
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.picking = !this.picking;
            cx.notify();
        });
        let name = FilePick::new("change-name", words::file_name(path).to_string(), format!("{path}. Changed files"))
            .path(path.clone())
            .open(self.picking)
            .on_click(toggle);
        let menu = self.picking.then(|| {
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.picking = false;
                    cx.notify();
                });
            };
            floating(Place::Below, self.menu(cx), close)
        });
        let bar = file_bar(cx)
            .children(lead)
            .child(with_menu(name, menu).min_w_0())
            .child(CodePanel::counts(entry.added, entry.removed, cx))
            .child(file_say(who, cx).text_right())
            .children(end);
        Some(bar.into_any_element())
    }

    fn menu(&self, cx: &mut Context<Self>) -> Menu {
        let (at, count) = self.place();
        let at = at.unwrap_or_default();
        let first = at.saturating_sub(LISTED / 2).min(count.saturating_sub(LISTED));
        let mixed = self.entries.iter().any(|entry| entry.key.0 != self.entries[0].key.0);
        let mut menu = Menu::new("changed-files").width(360.).title(words::count(count, "file"));
        for (index, entry) in self.entries.iter().enumerate().skip(first).take(LISTED) {
            let (repo, path) = entry.key.clone();
            let known = cx.replica().repos.get(&repo.base()).filter(|_| mixed).map(|repo| repo.name.as_str());
            let parts = known.into_iter().chain(path.rsplit_once('/').map(|(folder, _)| folder));
            let folder = parts.collect::<Vec<_>>().join("/");
            let (name, glyph) = (words::file_name(&path).to_string(), FileIcon::of(&path));
            let pick = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.picking = false;
                cx.emit(Wish::Diff { repo: repo.clone(), path: Some(path.clone()) });
                cx.notify();
            });
            menu = menu.item(name, pick).lead(file_icon(glyph, false).mt(px(2.))).checked(index == at);
            menu = menu.end(line_counts(entry.added, entry.removed, cx));
            if !folder.is_empty() {
                menu = menu.detail(folder);
            }
        }
        match self.file_wish(cx) {
            Some(wish) => {
                let open = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.picking = false;
                    cx.emit(wish.clone());
                    cx.notify();
                });
                menu.item("Open the file", open).icon(Icon::File).apart()
            }
            None => menu,
        }
    }

    /// The whole file, at its first changed line. A file that is gone has none.
    fn file_wish(&self, cx: &App) -> Option<Wish> {
        let (repo, path) = self.current()?;
        let file = self.changes.read(cx).file(&repo, &path)?;
        if file.status == FileStatus::Deleted {
            return None;
        }
        let first = file.hunks.first().and_then(|hunk| hunk.lines.iter().find(|line| line.old.is_none()));
        let at = first.and_then(|line| Some((line.new?, 1)));
        Some(Wish::File { repo, path, at })
    }

    fn hear(&mut self, _: &Entity<DiffView>, event: &DiffEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            DiffEvent::Unfold { path, block } => self.unfold(path.clone(), *block, cx),
            DiffEvent::Write(spot) => self.attach(spot, window, cx),
            DiffEvent::Revert { path, line, context } => self.revert(path, *line, context, cx),
            DiffEvent::Read { .. } | DiffEvent::Loaded => {}
        }
    }

    fn unfold(&mut self, path: SharedString, block: u32, cx: &mut Context<Self>) {
        let Some((repo, file)) = self.key(&path) else { return };
        let answer = cx.ask(Query::File { repo, path: file, rev: None });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::File(file)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.view.update(cx, |view, cx| view.unfold(&path, block, &file.text, cx));
            });
        })
        .detach();
    }

    /// Takes a block of the last turn out of its file. The thread notes it, with a button that puts it back.
    fn revert(&mut self, path: &str, line: u32, context: &str, cx: &mut Context<Self>) {
        let Some(checkpoint) = self.changes.read(cx).turn.clone() else { return };
        let Some((repo, file)) = self.key(path) else { return };
        let old_path = self.changes.read(cx).file(&repo, &file).and_then(|diff| diff.old_path.clone());
        let block = RevertedBlock { repo, path: file, line, context: context.to_string(), back: false };
        cx.command(Command::RevertBlock { checkpoint, block, old_path });
    }

    fn attach(&mut self, spot: &Spot, window: &mut Window, cx: &mut Context<Self>) {
        let Some((repo, path)) = self.key(&spot.path) else { return };
        let attachment = match self.view.read(cx).text_at(spot) {
            Some(text) => {
                let (from, to, old) = (spot.line, spot.line, spot.side == DiffSide::Old);
                Attachment::Lines { repo, path, from, to, text: text.into(), old, comment: None }
            }
            None => Attachment::File { repo, path },
        };
        self.scope.attach(attachment, window, cx);
    }

    fn empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let changes = self.changes.read(cx);
        if let Some(refusal) = &changes.refusal {
            let (title, detail) = words::refusal(refusal);
            let again = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.changes.update(cx, |changes, cx| changes.load(Duration::ZERO, cx));
            });
            return Empty::new(Icon::Warning, title, detail)
                .child(Button::new("again", "Retry").on_click(again))
                .into_any_element();
        }
        if !changes.loaded {
            let text = div().p(px(16.)).text_color(cx.colors().text_faint).child("Loading diff…");
            return waiting("diff-wait", text, cx);
        }
        let detail = match (changes.since, &self.scope.thread) {
            (Since::Turn, _) => "The last turn changed no file.",
            (Since::Commit, _) => "Everything is in a commit.",
            (_, Some(_)) => "The files that Claude changes come here.",
            (_, None) => "Pick a file on the left.",
        };
        Empty::new(Icon::Changes, "No changes yet", detail).into_any_element()
    }
}

impl Focusable for Diff {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.focus_handle(cx)
    }
}

impl Render for Diff {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.entries.is_empty() {
            // The view of the diff is not on the screen, and its place keeps the keyboard.
            let empty = self.empty(cx);
            return plain_rows([empty]).size_full().track_focus(&self.view.focus_handle(cx)).into_any_element();
        }
        AnyView::from(self.view.clone()).cached(StyleRefinement::default().size_full()).into_any_element()
    }
}
