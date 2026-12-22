//! The files that Claude changed, then the folders of each repository. A tree for the keyboard too.

mod draw;
mod entries;
mod menu;

use super::{
    Scope, Wish,
    changes::Changes,
    tree::{Folder, Key, Kind, Node, Tree, parent, parents},
};
use crate::{
    client::{Ask as _, News, about},
    go::Close,
};
use entries::{Making, Naming};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{DecisionId, DecisionKind, FoundFile, Live, Query, Reply, RuleMark, StepBody, ToolVerb, WorkspaceId};
use std::{collections::HashSet, rc::Rc};
use ui::prelude::*;

/// The folders with changes that open by themselves. A large change must not bury the tree.
const OPENED: usize = 3;

/// A row that the keyboard can reach.
#[derive(Clone, Debug, PartialEq)]
enum Stop {
    Change(Key),
    Node(Key),
    Found(Key),
}

impl Stop {
    fn key(&self) -> &Key {
        let (Self::Change(key) | Self::Node(key) | Self::Found(key)) = self;
        key
    }
}

struct RowMenu {
    stop: Stop,
    /// Where the user clicked. `None` is under the row.
    at: Option<Point<Pixels>>,
}

struct Found {
    text: String,
    files: Vec<(FoundFile, FileIcon)>,
}

pub struct Explorer {
    scope: Rc<Scope>,
    changes: Entity<Changes>,
    tree: Tree,
    nodes: Vec<Node>,
    /// The files that Claude read in this thread, and the number of steps behind this list.
    read: (usize, HashSet<String>),
    /// The proposed rules and the stale lines that wait for an answer.
    waiting: Vec<DecisionId>,
    filter: Entity<InputState>,
    has_shown_changes: bool,
    found: Option<Found>,
    asking: Task<()>,
    /// The file or the folder on the right.
    shown: Option<Key>,
    cursor: Option<Stop>,
    /// The entry to show when the tree has it.
    sought: Option<Key>,
    menu: Option<RowMenu>,
    menu_focus: FocusHandle,
    naming: Option<Naming>,
    /// What the last action did, for some seconds.
    notice: Option<SharedString>,
    telling: Task<()>,
    changes_scroll: UniformListScrollHandle,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Wish> for Explorer {}

impl Explorer {
    pub fn new(scope: Rc<Scope>, changes: Entity<Changes>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Go to file"));
            let subscriptions = vec![
                cx.observe(&changes, Self::show_changes),
                cx.subscribe(&client, Self::hear),
                cx.subscribe_in(&filter, window, |this, _, event, window, cx| match event {
                    InputEvent::Change => this.search(cx),
                    InputEvent::PressEnter { .. } => this.enter(window, cx),
                    _ => {}
                }),
            ];
            let mut this = Self {
                scope,
                changes,
                tree: Tree::default(),
                nodes: Vec::new(),
                read: (0, HashSet::new()),
                waiting: Vec::new(),
                filter,
                has_shown_changes: false,
                found: None,
                asking: Task::ready(()),
                shown: None,
                cursor: None,
                sought: None,
                menu: None,
                menu_focus: cx.focus_handle(),
                naming: None,
                notice: None,
                telling: Task::ready(()),
                changes_scroll: UniformListScrollHandle::new(),
                scroll: UniformListScrollHandle::new(),
                focus: cx.focus_handle(),
                _subscriptions: subscriptions,
            };
            let repos = this.scope.repos.clone();
            // Ten open repositories would hide each other.
            let open = if repos.len() > 3 { 1 } else { repos.len() };
            for repo in repos.into_iter().take(open) {
                this.open(&(repo, String::new()), cx);
            }
            this.know(cx);
            this.build(cx);
            this
        })
    }

    fn hear(&mut self, _: Entity<crate::client::Client>, news: &News, cx: &mut Context<Self>) {
        match news {
            News::Loaded => {
                for key in self.tree.known() {
                    self.ask(key, cx);
                }
            }
            News::Live(live) => {
                if let Live::FilesChanged { repo, paths } = &**live {
                    for key in self.tree.stale(repo, paths) {
                        self.ask(key, cx);
                    }
                }
            }
            _ => {}
        }
        let mine = self.scope.thread.as_ref().is_some_and(|thread| about(news, thread));
        if (mine || matches!(news, News::Loaded | News::Touch(_))) && self.know(cx) {
            self.build(cx);
            cx.notify();
        }
    }

    /// Opens the folders of the first answer only, so a folder that the user closes stays closed.
    fn show_changes(&mut self, _: Entity<Changes>, cx: &mut Context<Self>) {
        let mut folders: Vec<Key> = Vec::new();
        for (repo, file) in self.changes.read(cx).files() {
            let key = (repo.clone(), parent(&file.path).to_string());
            if !folders.contains(&key) {
                folders.push(key);
            }
        }
        if !std::mem::replace(&mut self.has_shown_changes, !folders.is_empty()) {
            for (repo, folder) in folders.into_iter().take(OPENED) {
                for above in parents(&folder).chain([folder.clone()]) {
                    self.open(&(repo.clone(), above), cx);
                }
            }
            self.build(cx);
        }
        cx.notify();
    }

    /// Reads the replica. True if a mark changed.
    fn know(&mut self, cx: &mut Context<Self>) -> bool {
        let replica = cx.replica();
        let waits = replica.decisions.values().filter(|decision| decision.is_open()).filter(|decision| {
            let repo = match &decision.kind {
                DecisionKind::Rule(rule) => &rule.repo,
                DecisionKind::Stale(line) => &line.repo,
                _ => return false,
            };
            self.scope.has(repo)
        });
        let waiting: Vec<DecisionId> = waits.map(|decision| decision.id.clone()).collect();
        let thread = self.scope.thread.as_ref();
        let open = thread.and_then(|thread| replica.open.get(thread));
        let count = open.map_or(0, |open| open.steps.values().map(|steps| steps.len()).sum());
        let mut changed = false;
        if count != self.read.0 {
            let roots: Vec<String> = thread
                .and_then(|thread| replica.threads.get(thread)?.cwd.clone())
                .into_iter()
                .chain(self.scope.repos.iter().filter_map(|repo| Some(replica.repos.get(&repo.base())?.path.clone())))
                .map(|path| format!("{}/", path.display()))
                .collect();
            let steps = open.into_iter().flat_map(|open| open.steps.values()).flat_map(|steps| steps.values());
            let targets = steps.filter_map(|step| match &step.body {
                StepBody::Tool(tool) if tool.verb == ToolVerb::Read => Some(tool.target.as_str()),
                _ => None,
            });
            let inside = |path: &str| {
                let root = roots.iter().find_map(|root| path.strip_prefix(root.as_str()));
                root.unwrap_or(path).to_string()
            };
            self.read = (count, targets.map(inside).collect());
            changed = true;
        }
        if waiting != self.waiting {
            self.waiting = waiting;
            changed = true;
            for key in self.tree.known() {
                self.ask(key, cx);
            }
        }
        changed
    }

    fn build(&mut self, cx: &mut Context<Self>) {
        let replica = cx.replica();
        let roots = self.scope.repos.iter().filter_map(|id| {
            let base = id.base();
            let repo = replica.repos.get(&base)?;
            let waits = self.waiting.iter().filter_map(|id| replica.decisions.get(id)).any(|decision| {
                matches!(&decision.kind, DecisionKind::Rule(rule) if rule.repo.base() == base)
                    || matches!(&decision.kind, DecisionKind::Stale(line) if line.repo.base() == base)
            });
            let covered = self.tree.has(&(id.clone(), String::new()), "CLAUDE.md");
            let rule = if waits { Some(RuleMark::Waiting) } else { covered.then_some(RuleMark::Covered) };
            Some((id.clone(), repo.name.clone(), rule))
        });
        self.nodes = self.tree.nodes(roots);
    }

    fn ask(&mut self, key: Key, cx: &mut Context<Self>) {
        let answer = cx.ask(Query::Tree { repo: key.0.clone(), folder: key.1.clone() });
        cx.spawn(async move |this, cx| {
            let folder = match answer.await {
                Ok(Reply::Tree(entries)) => Folder::Ready(entries),
                _ => Folder::Failed,
            };
            let _ = this.update(cx, |this, cx| {
                this.tree.set(key, folder);
                this.build(cx);
                this.scroll_to_sought();
                cx.notify();
            });
        })
        .detach();
    }

    fn open(&mut self, key: &Key, cx: &mut Context<Self>) {
        if self.tree.open(key) {
            self.ask(key.clone(), cx);
        }
    }

    fn toggle(&mut self, key: &Key, cx: &mut Context<Self>) {
        if self.tree.is_open(key) {
            self.tree.close(key);
        } else {
            self.open(key, cx);
        }
        self.build(cx);
        cx.notify();
    }

    /// Shows where the file is, with its folders open.
    pub fn reveal(&mut self, key: Option<Key>, cx: &mut Context<Self>) {
        if self.shown == key {
            return;
        }
        if let Some((repo, path)) = &key {
            for folder in parents(path) {
                self.open(&(repo.clone(), folder), cx);
            }
            self.build(cx);
            self.cursor = Some(Stop::Node((repo.clone(), path.clone())));
            self.sought.clone_from(&key);
            self.scroll_to_sought();
        }
        self.shown = key;
        cx.notify();
    }

    /// The answer about a new entry comes after the entry.
    fn scroll_to_sought(&mut self) {
        let Some(key) = &self.sought else { return };
        if let Some(index) = self.nodes.iter().position(|node| node.is_real() && node.key == *key) {
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
            self.sought = None;
        }
    }

    pub fn workspace(&self, cx: &App) -> Option<WorkspaceId> {
        let replica = cx.replica();
        let thread = self.scope.thread.as_ref().and_then(|thread| replica.threads.get(thread));
        thread.map(|thread| thread.workspace.clone()).or_else(|| {
            let repo = self.scope.repos.first()?;
            replica.workspaces.values().find(|workspace| workspace.repos.contains(&repo.base())).map(|w| w.id.clone())
        })
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let text = self.filter.read(cx).value().trim().to_string();
        let (false, Some(workspace)) = (text.is_empty(), self.workspace(cx)) else {
            self.asking = Task::ready(());
            self.found = None;
            return cx.notify();
        };
        let answer = cx.ask(Query::FindFile { workspace, text: text.clone() });
        self.asking = cx.spawn(async move |this, cx| {
            let Ok(Reply::Files(mut files)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                files.retain(|file| this.scope.has(&file.repo));
                files.iter_mut().for_each(|file| file.repo = this.scope.place(&file.repo));
                this.cursor = files.first().map(|file| Stop::Found((file.repo.clone(), file.path.clone())));
                let with_icon = |file: FoundFile| {
                    let icon = FileIcon::of(&file.path);
                    (file, icon)
                };
                this.found = Some(Found { text, files: files.into_iter().map(with_icon).collect() });
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            });
        });
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
        self.asking = Task::ready(());
        self.found = None;
        self.cursor = self.shown.clone().map(Stop::Node);
        cx.notify();
    }

    fn stops(&self, cx: &App) -> Vec<Stop> {
        if let Some(found) = &self.found {
            return found.files.iter().map(|(file, _)| Stop::Found((file.repo.clone(), file.path.clone()))).collect();
        }
        let changes = self.changes.read(cx).files().map(|(repo, file)| Stop::Change((repo.clone(), file.path.clone())));
        let nodes = self.nodes.iter().filter(|node| node.is_real()).map(|node| Stop::Node(node.key.clone()));
        changes.chain(nodes).collect()
    }

    fn go_to(&mut self, stop: Stop, cx: &mut Context<Self>) {
        match &stop {
            Stop::Change(key) => {
                let index =
                    self.changes.read(cx).files().position(|(repo, file)| (repo, &file.path) == (&key.0, &key.1));
                self.changes_scroll.scroll_to_item(index.unwrap_or(0), ScrollStrategy::Nearest);
            }
            Stop::Node(key) => {
                let index = self.nodes.iter().position(|node| node.is_real() && node.key == *key);
                self.scroll.scroll_to_item(index.unwrap_or(0), ScrollStrategy::Nearest);
            }
            Stop::Found(key) => {
                let files = self.found.iter().flat_map(|found| &found.files);
                let index = files.into_iter().position(|(file, _)| (&file.repo, &file.path) == (&key.0, &key.1));
                self.scroll.scroll_to_item(index.unwrap_or(0), ScrollStrategy::Nearest);
            }
        }
        self.cursor = Some(stop);
        cx.notify();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let stops = self.stops(cx);
        let at = self.cursor.as_ref().and_then(|cursor| stops.iter().position(|stop| stop == cursor));
        let next = match at {
            Some(at) => at.saturating_add_signed(by).min(stops.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(stop) = stops.into_iter().nth(next) {
            self.go_to(stop, cx);
        }
    }

    /// The right arrow opens a folder, then goes in it. The left arrow closes it, then goes out.
    fn side(&mut self, right: bool, cx: &mut Context<Self>) {
        let Some(Stop::Node(key)) = self.cursor.clone() else { return };
        let Some(node) = self.nodes.iter().find(|node| node.is_real() && node.key == key) else { return };
        match (right, node.kind) {
            (true, Kind::Folder { open: false }) | (false, Kind::Folder { open: true }) => self.toggle(&key, cx),
            (true, Kind::Folder { open: true }) => self.step(1, cx),
            (false, _) if !key.1.is_empty() => {
                let above = parent(&key.1).to_string();
                self.go_to(Stop::Node((key.0, above)), cx);
            }
            _ => {}
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.cursor.clone() {
            Some(Stop::Change((repo, path))) => cx.emit(Wish::Diff { repo, path: Some(path) }),
            Some(Stop::Found((repo, path))) => {
                self.clear(window, cx);
                cx.emit(Wish::File { repo, path, at: None });
            }
            Some(Stop::Node(key)) => {
                let is_folder = |node: &Node| matches!(node.kind, Kind::Folder { .. });
                match self.nodes.iter().find(|node| node.is_real() && node.key == key) {
                    Some(node) if is_folder(node) => self.toggle(&key, cx),
                    Some(_) => cx.emit(Wish::File { repo: key.0, path: key.1, at: None }),
                    None => {}
                }
            }
            None => {}
        }
    }

    /// The row of the cursor, for an action of the keyboard.
    fn on_row(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, Stop, &mut Window, &mut Context<Self>),
    ) {
        match self.cursor.clone() {
            Some(stop) if self.naming.is_none() && self.menu.is_none() => act(self, stop, window, cx),
            _ => cx.propagate(),
        }
    }

    fn make(&mut self, making: Making, window: &mut Window, cx: &mut Context<Self>) {
        self.on_row(window, cx, |this, stop, window, cx| this.name(stop, making, window, cx));
    }

    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        match () {
            () if self.naming.is_some() => self.cancel_name(window, cx),
            () if self.menu.is_some() => self.close_menu(window, cx),
            () => cx.propagate(),
        }
    }

    fn press(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.naming.is_some() || self.menu.is_some() {
            return;
        }
        let stroke = &event.keystroke;
        let held = &stroke.modifiers;
        if held.control || held.alt || held.platform {
            return;
        }
        match stroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pageup" => self.step(-12, cx),
            "pagedown" => self.step(12, cx),
            "home" => self.step(isize::MIN / 2, cx),
            "end" => self.step(isize::MAX / 2, cx),
            "left" => self.side(false, cx),
            "right" => self.side(true, cx),
            "enter" | "space" => self.enter(window, cx),
            "menu" => self.on_row(window, cx, |this, stop, window, cx| this.open_menu(stop, None, window, cx)),
            _ => {
                let Some(text) = stroke.key_char.clone().filter(|text| !text.chars().any(char::is_control)) else {
                    return;
                };
                self.filter.update(cx, |filter, cx| {
                    filter.set_value(text, window, cx);
                    let end = filter.text().len();
                    filter.set_selected_range(end..end, cx);
                    filter.focus(window, cx);
                });
                self.search(cx);
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

impl Focusable for Explorer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
