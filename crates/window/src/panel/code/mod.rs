//! The files of the repositories: what Claude changed, the explorer, the editor and the drawer.

mod changes;
mod debug;
mod diff;
mod draw;
mod drawer;
mod explorer;
mod file;
mod folder;
pub mod keys;
mod nav;
mod pick;
mod server;
mod text;
mod tree;

use super::PanelView;
use crate::{
    client::{Ask as _, News},
    go::{self, Overlay},
};
use changes::{Changes, Since};
use diff::Diff;
use drawer::Drawer;
use explorer::Explorer;
pub use file::drafts::{Drafts, Unsaved};
use file::{Changed, FileView};
use folder::FolderView;
use nav::{Nav, Spot};
use protocol::{Activity, Command, DebugAction, Live, RepoId, TextEdit, ThreadId};
use std::rc::Rc;
use tree::{Key, moved};
use ui::prelude::*;

/// The closed files that stay in memory. One more is not free, and the user rarely goes further back.
const KEPT: usize = 12;

/// The repositories that the panel shows, and the thread whose changes it marks.
pub struct Scope {
    /// The page of the panel.
    pub page: go::Target,
    pub repos: Vec<RepoId>,
    pub thread: Option<ThreadId>,
}

impl Scope {
    /// The folder of the thread for a repository: the repository itself or its worktree.
    fn place(&self, repo: &RepoId) -> RepoId {
        if self.repos.contains(repo) {
            return repo.clone();
        }
        let base = repo.base();
        self.repos.iter().find(|known| known.base() == base).unwrap_or(repo).clone()
    }

    fn has(&self, repo: &RepoId) -> bool {
        self.repos.iter().any(|known| known.base() == repo.base())
    }
}

pub enum CodeTarget {
    File {
        repo: RepoId,
        path: String,
        line: Option<u32>,
    },
    /// The diff of the thread, on one file if `path` is given. With `turn`, only the last turn that changed files.
    Changes {
        repo: RepoId,
        path: Option<String>,
        turn: bool,
    },
    /// What Claude reads in a folder.
    Folder {
        repo: RepoId,
        folder: String,
    },
}

/// What a part of the panel asks to the others.
#[derive(Debug, Clone)]
pub enum Wish {
    /// The line and the column start at 1.
    File {
        repo: RepoId,
        path: String,
        at: Option<(u32, u32)>,
    },
    Diff {
        repo: RepoId,
        path: Option<String>,
    },
    Folder {
        repo: RepoId,
        folder: String,
    },
    /// A file or a folder has a new name.
    Moved {
        repo: RepoId,
        from: String,
        to: String,
    },
    Found {
        word: String,
        places: Vec<protocol::Place>,
    },
    /// Changes in many files. `old` is the text that each one replaces.
    Edit {
        repo: RepoId,
        edits: Vec<TextEdit>,
        old: Option<String>,
    },
}

impl Wish {
    fn at(place: protocol::Place) -> Self {
        Self::File { repo: place.repo, path: place.path, at: Some((place.line, place.column)) }
    }
}

/// The text of a wait, only if the wait is long.
fn waiting(id: impl Into<ElementId>, element: Div, cx: &App) -> AnyElement {
    motion::late(element, id, cx)
}

struct Open {
    key: Key,
    view: Entity<FileView>,
    _subscriptions: [Subscription; 2],
}

pub struct CodePanel {
    scope: Rc<Scope>,
    changes: Entity<Changes>,
    explorer: Entity<Explorer>,
    diff: Entity<Diff>,
    /// The last one that the user saw is at the end.
    files: Vec<Open>,
    folder: Option<(Key, Entity<FolderView>, Subscription)>,
    drawer: Entity<Drawer>,
    spot: Spot,
    nav: Nav,
    /// The panel was on the screen. Before that, the way back does not stop on its first page.
    seen: bool,
    recent: bool,
    /// The menu that confirms the revert of the last turn is open.
    reverting: bool,
    /// The explorer shows. Beside a thread, it folds when a file opens.
    tree: bool,
    help: server::Help,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl CodePanel {
    pub fn new(scope: Scope, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let scope = Rc::new(scope);
        let changes = Changes::new(scope.thread.clone(), scope.repos.clone(), cx);
        let explorer = Explorer::new(scope.clone(), changes.clone(), window, cx);
        let diff = Diff::new(scope.clone(), changes.clone(), window, cx);
        let drawer = Drawer::new(scope.clone(), cx);
        let client = cx.client();
        cx.new(|cx| {
            let subscriptions = vec![
                cx.subscribe(&client, |this: &mut Self, _, news, cx| {
                    if let News::Live(live) = news
                        && let Live::Language(server) = &**live
                        && this.hear_server(server)
                    {
                        cx.notify();
                    }
                }),
                cx.observe(&changes, |_: &mut Self, _, cx| cx.notify()),
                cx.observe(&drawer, |_, _, cx| cx.notify()),
                cx.observe(&diff, |_, _, cx| cx.notify()),
                cx.subscribe_in(&explorer, window, |this, _, wish, window, cx| this.wish(wish, window, cx)),
                cx.subscribe_in(&diff, window, |this, _, wish, window, cx| this.wish(wish, window, cx)),
                cx.subscribe_in(&drawer, window, |this, _, wish, window, cx| this.wish(wish, window, cx)),
            ];
            Self {
                scope,
                changes,
                explorer,
                diff,
                files: Vec::new(),
                folder: None,
                drawer,
                spot: Spot::Diff(None),
                nav: Nav::new(Spot::Diff(None)),
                seen: false,
                recent: false,
                reverting: false,
                tree: true,
                help: server::Help::default(),
                focus: cx.focus_handle(),
                _subscriptions: subscriptions,
            }
        })
    }

    /// Shows a target of the thread. A file that comes while the user does not browse the code shows alone, without
    /// the list of files.
    pub fn show(&mut self, target: CodeTarget, browsing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !browsing && self.scope.thread.is_some() {
            self.tree = !matches!(target, CodeTarget::File { .. });
        }
        let wish = match target {
            CodeTarget::File { repo, path, line } => Wish::File { repo, path, at: line.map(|line| (line, 1)) },
            CodeTarget::Changes { repo, path, turn } => {
                if turn {
                    self.changes.update(cx, |changes, cx| changes.set_since(Since::Turn, cx));
                }
                Wish::Diff { repo, path }
            }
            CodeTarget::Folder { repo, folder } => Wish::Folder { repo, folder },
        };
        self.wish(&wish, window, cx);
    }

    /// The number of files that the thread changed.
    pub fn changed(&self, cx: &App) -> usize {
        self.changes.read(cx).size().0
    }

    fn wish(&mut self, wish: &Wish, window: &mut Window, cx: &mut Context<Self>) {
        let spot = match wish.clone() {
            Wish::File { repo, path, at } => Spot::File((self.scope.place(&repo), path), at),
            Wish::Diff { repo, path } => Spot::Diff(path.map(|path| (self.scope.place(&repo), path))),
            Wish::Folder { repo, folder } => Spot::Folder((self.scope.place(&repo), folder)),
            Wish::Found { word, places } => {
                return self.drawer.update(cx, |drawer, cx| drawer.find(word, places, window, cx));
            }
            Wish::Moved { repo, from, to } => return self.follow(&repo, &from, &to, window, cx),
            Wish::Edit { repo, edits, old } => return self.edit(repo, edits, old.as_deref(), window, cx),
        };
        if self.seen {
            self.nav.leave(self.here(cx));
            self.nav.go(spot.clone());
        } else {
            self.nav = Nav::new(spot.clone());
        }
        self.present(spot, window, cx);
    }

    /// The place of now, to find it again.
    fn here(&self, cx: &App) -> Spot {
        match &self.spot {
            Spot::Diff(_) => Spot::Diff(self.diff.read(cx).current()),
            Spot::File(key, _) => Spot::File(key.clone(), self.file().and_then(|file| file.read(cx).spot(cx))),
            Spot::Folder(key) => Spot::Folder(key.clone()),
        }
    }

    fn file(&self) -> Option<&Entity<FileView>> {
        let Spot::File(key, _) = &self.spot else { return None };
        self.files.iter().find(|open| open.key == *key).map(|open| &open.view)
    }

    fn present(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        self.recent = false;
        let stays = matches!((&self.spot, &spot), (Spot::File(from, _), Spot::File(to, _)) if from == to);
        if let Some(left) = self.file().filter(|_| !stays) {
            left.update(cx, |file, cx| file.rest(cx));
        }
        let shown = match &spot {
            Spot::Diff(key) => {
                self.diff.update(cx, |diff, cx| diff.show(key.clone(), cx));
                None
            }
            Spot::File(key, at) => {
                self.open(key, window, cx).update(cx, |view, cx| {
                    view.wake(window, cx);
                    if let Some(at) = at {
                        view.go_to(*at, window, cx);
                    }
                });
                Some(key.clone())
            }
            Spot::Folder(key) => {
                if self.folder.as_ref().is_none_or(|(known, ..)| known != key) {
                    let view = FolderView::new(self.scope.clone(), key.clone(), window, cx);
                    let wishes =
                        cx.subscribe_in(&view, window, |this, _, wish, window, cx| this.wish(wish, window, cx));
                    self.folder = Some((key.clone(), view, wishes));
                }
                Some(key.clone())
            }
        };
        let file = match &spot {
            Spot::File(key, _) => Some(key.1.as_str()).filter(|path| file::has_text(path)),
            _ => None,
        };
        let repo = shown.as_ref().map(|(repo, _)| repo.clone());
        self.drawer.update(cx, |drawer, cx| drawer.about(repo, file, cx));
        self.explorer.update(cx, |explorer, cx| explorer.reveal(shown, cx));
        self.spot = spot;
        self.view_focus(cx).focus(window, cx);
        cx.notify();
    }

    fn open(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) -> Entity<FileView> {
        if let Some(index) = self.files.iter().position(|open| open.key == *key) {
            let open = self.files.remove(index);
            let view = open.view.clone();
            self.files.push(open);
            return view;
        }
        let view = FileView::new(self.scope.clone(), key.clone(), window, cx);
        let subscriptions = [
            cx.subscribe_in(&view, window, |this, _, wish: &Wish, window, cx| this.wish(wish, window, cx)),
            cx.subscribe(&view, |_, _, _: &Changed, cx| cx.notify()),
        ];
        self.files.push(Open { key: key.clone(), view: view.clone(), _subscriptions: subscriptions });
        if self.files.len() > KEPT
            && let Some(index) = self.files[..KEPT].iter().position(|open| !open.view.read(cx).is_dirty())
        {
            self.files.remove(index);
        }
        view
    }

    /// The changed file before or after the one on the screen, in the same view: a diff stays a diff.
    fn walk_changes(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (keys, at) = self.changed_place(cx);
        let next = match at {
            Some(at) if back => at.checked_sub(1),
            Some(at) => Some(at + 1),
            None if back => keys.len().checked_sub(1),
            None => Some(0),
        };
        let Some((repo, path)) = next.and_then(|next| keys.get(next)).cloned() else { return };
        let wish = match self.spot {
            Spot::File(..) => Wish::File { repo, path, at: None },
            _ => Wish::Diff { repo, path: Some(path) },
        };
        self.wish(&wish, window, cx);
    }

    /// The changed files, and where the one on the screen is among them.
    fn changed_place(&self, cx: &App) -> (Vec<Key>, Option<usize>) {
        let changes = self.changes.read(cx);
        let keys: Vec<Key> = changes.files().map(|(repo, file)| (repo.clone(), file.path.clone())).collect();
        let now = match &self.spot {
            Spot::File(key, _) => Some(key.clone()),
            Spot::Diff(_) => self.diff.read(cx).current(),
            Spot::Folder(_) => None,
        };
        let at = now.and_then(|now| keys.iter().position(|key| *key == now));
        (keys, at)
    }

    pub(crate) fn can_step(&self, back: bool) -> bool {
        self.nav.can_step(back)
    }

    pub(crate) fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.nav.leave(self.here(cx));
        let Some(spot) = self.nav.step(back) else { return false };
        self.present(spot, window, cx);
        true
    }

    /// A text that the user did not save changes in its editor. The engine writes the other files.
    fn edit(
        &mut self,
        repo: RepoId,
        mut edits: Vec<TextEdit>,
        old: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for open in &self.files {
            let here = open.key.0 == repo && edits.iter().any(|edit| edit.path == open.key.1);
            if here && open.view.read(cx).is_dirty() {
                open.view.update(cx, |view, cx| view.edit(&edits, old, window, cx));
                edits.retain(|edit| edit.path != open.key.1);
            }
        }
        if !edits.is_empty() {
            cx.command(Command::ApplyEdits { repo, edits });
        }
    }

    /// The open files go with their entry to its new place. A text that is not saved goes too.
    fn follow(&mut self, repo: &RepoId, from: &str, to: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.nav.leave(self.here(cx));
        self.nav.rename(repo, from, to);
        self.files.retain(|open| {
            let path = moved(&open.key.1, from, to).filter(|_| open.key.0 == *repo);
            let Some(path) = path else { return true };
            // The view leaves its draft at its path when it closes.
            open.view.update(cx, |view, _| view.path = path);
            false
        });
        Drafts::rename(repo, from, to, cx);
        let spot = self.nav.now().clone();
        if spot != self.spot {
            self.present(spot, window, cx);
            self.explorer.focus_handle(cx).focus(window, cx);
        }
    }

    fn view_focus(&self, cx: &App) -> FocusHandle {
        match &self.spot {
            Spot::Diff(_) => self.diff.focus_handle(cx),
            Spot::File(..) => self.file().map_or_else(|| self.focus.clone(), |file| file.focus_handle(cx)),
            Spot::Folder(_) => {
                self.folder.as_ref().map_or_else(|| self.focus.clone(), |(_, view, _)| view.focus_handle(cx))
            }
        }
    }

    fn on_file(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut FileView, &mut Window, &mut Context<FileView>),
    ) {
        match self.file().cloned() {
            Some(file) => file.update(cx, |file, cx| act(file, window, cx)),
            None => cx.propagate(),
        }
    }

    /// The same for an action on a word or on a line. An image has none.
    fn on_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut FileView, &mut Window, &mut Context<FileView>),
    ) {
        self.on_file(
            window,
            cx,
            |file, window, cx| if file.shows_text() { act(file, window, cx) } else { cx.propagate() },
        );
    }

    fn debug(&mut self, action: DebugAction, cx: &mut Context<Self>) {
        if !debug::act(&self.scope, action, cx) {
            cx.propagate();
        }
    }

    /// Goes on with the program that stopped, or starts the test or the file under the cursor.
    fn debug_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !debug::act(&self.scope, DebugAction::Continue, cx) {
            self.on_file(window, cx, |file, _, cx| file.debug(cx));
        }
    }

    /// Escape closes one thing at a time, from the nearest to the farthest.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closed = match self.file().cloned() {
            _ if self.recent => {
                self.recent = false;
                true
            }
            Some(file) if file.update(cx, |file, cx| file.dismiss(window, cx)) => true,
            _ if self.drawer.focus_handle(cx).contains_focused(window, cx) => {
                self.view_focus(cx).focus(window, cx);
                true
            }
            _ => false,
        };
        if closed { cx.notify() } else { cx.propagate() }
    }
}

impl PanelView for CodePanel {
    fn actions(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = *cx.colors();
        let changes = self.changes.read(cx);
        if self.scope.thread.is_none() || changes.size().0 == 0 {
            return Vec::new();
        }
        let branch = changes.branch().map(|branch| {
            div().type_small().text_color(c.text_faint).max_w(px(200.)).truncate().pr(px(4.)).child(branch.to_string())
        });
        let thread = self.scope.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread));
        let shipped = thread.is_some_and(|thread| thread.activity == Activity::Shipped);
        let deliver = Button::new("deliver", if shipped { "Ship again" } else { "Ship" });
        let deliver = if shipped { deliver } else { deliver.primary() }.on_click(go::open(Overlay::Deliver));
        branch.map(IntoElement::into_any_element).into_iter().chain([deliver.into_any_element()]).collect()
    }
}

impl Focusable for CodePanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view_focus(cx)
    }
}
