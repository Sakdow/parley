//! What Claude changed, one file after the other. The view of the lines is the one of the pull requests. This part gives
//! it the files of the thread and turns its events into wishes.

use super::{
    Scope, Wish,
    changes::{Changes, Since},
    tree::Key,
    waiting,
};
use crate::{
    client::Ask as _,
    go,
    panel::diff::{DiffEvent, DiffView, Spot},
    words,
};
use protocol::{Attachment, Command, DiffSide, FileDiff, FileStatus, Query, Reply, RevertedBlock};
use std::{rc::Rc, time::Duration};
use ui::prelude::*;

pub struct Diff {
    scope: Rc<Scope>,
    changes: Entity<Changes>,
    view: Entity<DiffView>,
    /// What the view has, to leave it alone when nothing changed.
    files: Vec<FileDiff>,
    /// The file behind each path of the view, in the same order.
    keys: Vec<Key>,
    top: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Wish> for Diff {}

impl Diff {
    pub fn new(scope: Rc<Scope>, changes: Entity<Changes>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let view = DiffView::new(|_, _, _| div().into_any_element(), cx);
            view.update(cx, |view, _| view.can_write(scope.thread.is_some()));
            let subscriptions = vec![
                cx.observe(&changes, |this: &mut Self, _, cx| this.read(cx)),
                cx.subscribe_in(&view, window, Self::hear),
            ];
            let mut this = Self {
                scope,
                changes,
                view,
                files: Vec::new(),
                keys: Vec::new(),
                top: None,
                _subscriptions: subscriptions,
            };
            this.read(cx);
            this
        })
    }

    /// The view knows a file by its path. With two repositories, the path starts with the name of its repository.
    fn read(&mut self, cx: &mut Context<Self>) {
        let changes = self.changes.read(cx);
        let mixed = changes.repos.iter().filter(|repo| !repo.files.is_empty()).count() > 1;
        let (mut keys, mut files) = (Vec::new(), Vec::new());
        for (repo, file) in changes.files() {
            let mut shown = file.clone();
            if mixed && let Some(known) = cx.replica().repos.get(&repo.base()) {
                shown.path = format!("{}/{}", known.name, file.path);
            }
            keys.push((repo.clone(), file.path.clone()));
            files.push(shown);
        }
        self.keys = keys;
        let can_revert = changes.since == Since::Turn && changes.turn.is_some();
        self.view.update(cx, |view, cx| view.can_revert(can_revert, cx));
        if files != self.files {
            self.files.clone_from(&files);
            self.view.update(cx, |view, cx| view.set_files(files, cx));
        }
        cx.notify();
    }

    pub fn show(&mut self, file: Option<Key>, cx: &mut Context<Self>) {
        let index = file.and_then(|file| self.keys.iter().position(|key| *key == file));
        if let Some(file) = index.and_then(|index| self.files.get(index)) {
            self.view.update(cx, |view, cx| view.reveal(&file.path, None, cx));
        }
    }

    fn key(&self, path: &str) -> Option<Key> {
        let index = self.files.iter().position(|file| file.path == path)?;
        self.keys.get(index).cloned()
    }

    /// The file at the top of the view.
    pub fn current(&self) -> Option<Key> {
        self.top.as_ref().and_then(|path| self.key(path)).or_else(|| self.keys.first().cloned())
    }

    fn hear(&mut self, _: &Entity<DiffView>, event: &DiffEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            DiffEvent::Top(path) => {
                self.top = Some(path.clone());
                cx.notify();
            }
            DiffEvent::Unfold { path, block } => self.unfold(path.clone(), *block, cx),
            DiffEvent::Write(spot) => self.attach(spot, window, cx),
            DiffEvent::Revert { path, line, context } => self.revert(path, *line, context, cx),
            DiffEvent::Read { .. } | DiffEvent::Loaded | DiffEvent::Left => {}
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
        // Claude reads the file of now, and a removed line is not in it.
        let file = Attachment::File { repo: repo.clone(), path: path.clone() };
        let text = self.view.read(cx).text_at(spot).filter(|_| spot.side == DiffSide::New);
        let lines =
            text.map(|text| Attachment::Lines { repo, path, from: spot.line, to: spot.line, text: text.into() });
        window.dispatch_action(Box::new(go::Attach(lines.unwrap_or(file))), cx);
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
        let detail = if self.scope.thread.is_some() {
            "Files that Claude changes appear here. Pick a file on the left."
        } else {
            "Pick a file on the left."
        };
        Empty::new(Icon::Changes, "No changes yet", detail).into_any_element()
    }

    /// Over the head of the first file, which stays at the top of the view.
    fn open_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let key = self.current()?;
        let index = self.keys.iter().position(|other| *other == key)?;
        let file = self.files.get(index)?;
        if file.status == FileStatus::Deleted || file.binary {
            return None;
        }
        let first = file.hunks.first().and_then(|hunk| hunk.lines.iter().find(|line| line.old.is_none()));
        let at = first.and_then(|line| Some((line.new?, 1)));
        let open = cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(Wish::File { repo: key.0.clone(), path: key.1.clone(), at });
        });
        let button = Button::new("see-file", "View file").quiet().small().on_click(open);
        Some(div().absolute().top(px(2.)).right(px(14.)).type_small().child(button).into_any_element())
    }
}

impl Focusable for Diff {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.focus_handle(cx)
    }
}

impl Render for Diff {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().relative().size_full();
        if self.files.is_empty() {
            return root.child(self.empty(cx));
        }
        let view = AnyView::from(self.view.clone()).cached(StyleRefinement::default().size_full());
        root.child(view).children(self.open_button(cx))
    }
}
