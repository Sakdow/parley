//! The page of the code: one copy of a repository at a time, with its open files, its change, and the list of all
//! the copies.

mod menus;
mod trees;

use super::{
    CodePanel, CodeTarget, Drafts, Heard, Scope, Wish,
    changes::Since,
    explorer::Explorer,
    keys,
    nav::Spot,
    tree::{Key, moved},
};
use crate::{
    client::{Ask as _, News},
    go::{self, FindFile, Target},
    words,
};
use menus::Shown;
use protocol::{Live, Query, Refusal, Reply, RepoCopy, RepoId, ThreadId, ThreadStatus, WorkspaceId, replica::Touch};
use std::{collections::HashMap, time::Duration};
use ui::prelude::*;

/// Git reads each copy again after a change of a file. One reading is enough for many changes.
const PAUSE: Duration = Duration::from_secs(1);
/// More tabs than this are too narrow for their names.
const TABS: usize = 6;
/// The copies that keep their open files in memory.
const KEPT: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    /// A file, or a folder that Claude reads.
    File,
    Changes,
    Worktrees,
}

/// What a copy of a repository is for.
pub struct Used {
    pub mark: WorkMark,
    pub name: String,
    pub target: Target,
    /// Claude is at work there now.
    pub works: bool,
}

impl Used {
    pub fn of(copy: &RepoCopy, cx: &App) -> Option<Self> {
        let replica = cx.replica();
        if let Some(thread) = copy.thread.as_ref().and_then(|thread| replica.threads.get(thread)) {
            let works = thread.status == ThreadStatus::Working;
            let ticket = replica.work_of(&thread.id).and_then(|work| replica.tickets.get(&work.ticket));
            return Some(match ticket {
                Some(ticket) => Self {
                    mark: crate::tickets::act::mark(ticket),
                    name: ticket.title.clone(),
                    target: Target::Ticket(ticket.id.clone()),
                    works,
                },
                None => Self {
                    mark: WorkMark::thread(),
                    name: words::thread_title(thread),
                    target: Target::Thread(thread.id.clone()),
                    works,
                },
            });
        }
        let pull = replica.pulls.get(copy.review.as_ref()?)?;
        let thread = pull.review.thread.as_ref().and_then(|thread| replica.threads.get(thread));
        Some(Self {
            mark: WorkMark::review(pull.author.clone()),
            name: format!("Review of #{}", pull.number),
            target: Target::Review(pull.id.clone()),
            works: thread.is_some_and(|thread| thread.status == ThreadStatus::Working),
        })
    }
}

/// The panel of one copy.
struct Held {
    copy: RepoId,
    thread: Option<ThreadId>,
    panel: Entity<CodePanel>,
    /// The page did not choose the first file yet.
    fresh: bool,
    _subscriptions: [Subscription; 3],
}

pub struct CodePage {
    workspace: Option<WorkspaceId>,
    repos: Vec<RepoId>,
    copies: Vec<RepoCopy>,
    /// The first answer came.
    loaded: bool,
    refusal: Option<Refusal>,
    /// The copy on the screen.
    at: Option<RepoId>,
    /// The last one that the user saw is at the end.
    held: Vec<Held>,
    tab: Tab,
    /// The tab before the one of the worktrees.
    before: Tab,
    /// The open files, of all the copies.
    files: Vec<Key>,
    disk: HashMap<RepoId, u64>,
    menu: Option<Shown>,
    finding: bool,
    /// The copies must be read again, after this pause.
    stale: Option<Duration>,
    asking: Option<Task<()>>,
    measuring: Option<Task<()>>,
    focus: FocusHandle,
    _news: Subscription,
}

impl CodePage {
    pub fn new(workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let client = cx.client();
        cx.new(|cx| {
            let mut this = Self {
                repos: Self::repos_of(workspace.as_ref(), cx),
                workspace,
                copies: Vec::new(),
                loaded: false,
                refusal: None,
                at: None,
                held: Vec::new(),
                tab: Tab::File,
                before: Tab::File,
                files: Vec::new(),
                disk: HashMap::new(),
                menu: None,
                finding: false,
                stale: Some(Duration::ZERO),
                asking: None,
                measuring: None,
                focus: cx.focus_handle(),
                _news: cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| {
                    this.hear_news(news, window, cx);
                }),
            };
            this.at = this.repos.first().cloned();
            this.make(window, cx);
            this
        })
    }

    fn repos_of(workspace: Option<&WorkspaceId>, cx: &App) -> Vec<RepoId> {
        let workspace = workspace.and_then(|workspace| cx.replica().workspaces.get(workspace));
        workspace.map(|workspace| workspace.repos.clone()).unwrap_or_default()
    }

    fn hear_news(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        let wait = match news {
            News::Loaded => Duration::ZERO,
            News::Touch(Touch::Shell) => {
                let repos = Self::repos_of(self.workspace.as_ref(), cx);
                if repos == self.repos {
                    return cx.notify();
                }
                self.repos = repos;
                self.held.clear();
                self.at = self.at.take().filter(|at| self.repos.contains(&at.base())).or(self.repos.first().cloned());
                self.make(window, cx);
                Duration::ZERO
            }
            News::Touch(Touch::Thread(thread))
                if self.copies.iter().any(|copy| copy.thread.as_ref() == Some(thread)) =>
            {
                return cx.notify();
            }
            News::Live(live) => match &**live {
                Live::CopiesChanged { repo } if self.repos.contains(&repo.base()) => Duration::ZERO,
                // The other copies show only in the list, which reads them all when it opens.
                Live::FilesChanged { repo, .. } if self.tab == Tab::Worktrees || self.at.as_ref() == Some(repo) => {
                    PAUSE
                }
                _ => return,
            },
            _ => return,
        };
        self.stale = Some(self.stale.map_or(wait, |stale| stale.min(wait)));
        cx.notify();
    }

    fn load(&mut self, wait: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone() else {
            self.loaded = true;
            return;
        };
        self.asking = Some(cx.spawn_in(window, async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let Ok(answer) = this.update(cx, |_, cx| cx.ask(Query::Copies { workspace })) else { return };
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = None;
                match answer {
                    Ok(Reply::Copies(copies)) => this.know(copies, window, cx),
                    Ok(_) => {}
                    Err(refusal) => this.refusal = Some(refusal),
                }
                cx.notify();
            });
        }));
    }

    fn know(&mut self, copies: Vec<RepoCopy>, window: &mut Window, cx: &mut Context<Self>) {
        (self.loaded, self.refusal, self.copies) = (true, None, copies);
        let known = |id: &RepoId| self.copies.iter().any(|copy| copy.id == *id) || self.repos.contains(id);
        self.files.retain(|(repo, _)| known(repo));
        self.disk.retain(|repo, _| known(repo));
        let gone = self.at.as_ref().is_some_and(|at| !known(at));
        let copies = &self.copies;
        let thread_of = |id: &RepoId| copies.iter().find(|copy| copy.id == *id).and_then(|copy| copy.thread.clone());
        self.held.retain(|held| known(&held.copy) && thread_of(&held.copy) == held.thread);
        if gone {
            self.at = self.at.as_ref().map(RepoId::base);
            self.tab = if self.tab == Tab::Changes { Tab::File } else { self.tab };
        }
        self.make(window, cx);
        for held in &self.held {
            let copy = self.copies.iter().find(|copy| copy.id == held.copy).cloned();
            held.panel.read(cx).explorer.clone().update(cx, |explorer, cx| {
                if explorer.copy != copy {
                    explorer.copy = copy;
                    cx.notify();
                }
            });
        }
    }

    fn copy(&self, id: &RepoId) -> Option<&RepoCopy> {
        self.copies.iter().find(|copy| copy.id == *id)
    }

    fn here(&self) -> Option<&Held> {
        self.held.iter().find(|held| Some(&held.copy) == self.at.as_ref())
    }

    fn panel(&self) -> Option<&Entity<CodePanel>> {
        self.here().map(|held| &held.panel)
    }

    fn explorer(&self, cx: &App) -> Option<Entity<Explorer>> {
        Some(self.panel()?.read(cx).explorer.clone())
    }

    /// The thread of the copy on the screen.
    pub fn thread(&self) -> Option<ThreadId> {
        self.here()?.thread.clone()
    }

    /// The view of the copy on the screen, made the first time that the user opens it.
    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.at.clone() else { return };
        if let Some(index) = self.held.iter().position(|held| held.copy == at) {
            let held = self.held.remove(index);
            return self.held.push(held);
        }
        let repos = self.repos.iter().map(|repo| if *repo == at.base() { at.clone() } else { repo.clone() });
        let thread = self.copy(&at).map_or_else(|| at.worktree(), |copy| copy.thread.clone());
        let scope =
            Scope { page: Target::Files, repos: repos.collect(), thread: thread.clone(), copy: Some(at.clone()) };
        let panel = CodePanel::new(scope, window, cx);
        let explorer = panel.read(cx).explorer.clone();
        let copy = self.copy(&at).cloned();
        explorer.update(cx, |explorer, _| explorer.copy = copy);
        let subscriptions = [
            cx.observe_in(&panel, window, |this, panel, window, cx| {
                if this.panel() == Some(&panel) {
                    this.follow(window, cx);
                    cx.notify();
                }
            }),
            cx.observe_in(&explorer, window, |this, _, window, cx| this.follow(window, cx)),
            cx.subscribe_in(&panel, window, |this, panel, heard, window, cx| {
                if this.panel() == Some(panel) {
                    this.hear(heard, window, cx);
                }
            }),
        ];
        self.held.push(Held { copy: at, thread, panel, fresh: true, _subscriptions: subscriptions });
        if self.held.len() > KEPT {
            self.held.remove(0);
        }
    }

    /// The marks of the page that come from the panel: the change on the screen, and the first file of a copy.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel().cloned() else { return };
        let view = panel.read(cx);
        let explorer = view.explorer.clone();
        let changed = (self.tab == Tab::Changes).then(|| view.diff.read(cx).current()).flatten();
        let finding = explorer.read(cx).is_finding(cx);
        if finding != self.finding {
            self.finding = finding;
            cx.notify();
        }
        if explorer.read(cx).changed != changed {
            explorer.update(cx, |explorer, cx| {
                explorer.changed = changed;
                cx.notify();
            });
        }
        let waits = self.tab == Tab::File && !finding && self.here().is_some_and(|held| held.fresh);
        let Some(first) = waits.then(|| panel.read(cx).first(cx)).flatten() else { return };
        self.settle();
        if let Some((repo, path)) = first {
            panel.update(cx, |panel, cx| panel.wish(&Wish::File { repo, path, at: None }, window, cx));
        }
        cx.notify();
    }

    /// The user chose what to read in this copy.
    fn settle(&mut self) {
        let at = self.at.clone();
        for held in self.held.iter_mut().filter(|held| Some(&held.copy) == at.as_ref()) {
            held.fresh = false;
        }
    }

    fn hear(&mut self, heard: &Heard, window: &mut Window, cx: &mut Context<Self>) {
        match heard {
            Heard::Shown(spot) => {
                self.settle();
                self.menu = None;
                self.tab = match spot {
                    Spot::Diff(_) => Tab::Changes,
                    Spot::File(key, _) => {
                        self.hold(key.clone());
                        Tab::File
                    }
                    Spot::Folder(_) => Tab::File,
                };
                self.follow(window, cx);
            }
            Heard::Elsewhere(wish) => {
                if let Some(repo) = wish.repo() {
                    self.choose(&repo.clone(), window, cx);
                }
                self.wish(wish, window, cx);
            }
            Heard::Moved { repo, from, to } => {
                for (_, path) in self.files.iter_mut().filter(|(other, _)| other == repo) {
                    if let Some(new) = moved(path, from, to) {
                        *path = new;
                    }
                }
            }
        }
        cx.notify();
    }

    /// Gives a tab to a file. The one that the user opened first goes, if there are too many.
    fn hold(&mut self, key: Key) {
        if self.files.contains(&key) {
            return;
        }
        self.files.push(key);
        if self.files.len() > TABS {
            self.files.remove(0);
        }
    }

    fn wish(&mut self, wish: &Wish, window: &mut Window, cx: &mut Context<Self>) {
        self.settle();
        if let Some(panel) = self.panel().cloned() {
            panel.update(cx, |panel, cx| panel.wish(wish, window, cx));
        }
    }

    /// Puts a copy on the screen, with the folders that are open in the one before.
    fn choose(&mut self, id: &RepoId, window: &mut Window, cx: &mut Context<Self>) {
        if self.at.as_ref() == Some(id) {
            return;
        }
        let opened = self.explorer(cx).map(|explorer| explorer.read(cx).opened()).unwrap_or_default();
        self.at = Some(id.clone());
        self.finding = false;
        self.make(window, cx);
        if let Some(explorer) = self.explorer(cx) {
            explorer.update(cx, |explorer, cx| explorer.open_like(opened, cx));
        }
        cx.notify();
    }

    /// The files of a copy: the last one that is open, else the first one to read.
    fn browse(&mut self, id: &RepoId, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.choose(id, window, cx);
        self.tab = Tab::File;
        if let Some((repo, path)) = self.files.iter().rfind(|(repo, _)| repo == id).cloned() {
            return self.wish(&Wish::File { repo, path, at: None }, window, cx);
        }
        for held in self.held.iter_mut().filter(|held| held.copy == *id) {
            held.fresh = true;
        }
        self.focus.focus(window, cx);
        self.follow(window, cx);
        cx.notify();
    }

    /// The whole change of a copy.
    fn review(&mut self, id: &RepoId, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.choose(id, window, cx);
        self.see(Since::Start, cx);
        self.wish(&Wish::Diff { repo: id.clone(), path: None }, window, cx);
    }

    fn see(&self, since: Since, cx: &mut Context<Self>) {
        if let Some(panel) = self.panel() {
            panel.read(cx).changes.clone().update(cx, |changes, cx| changes.set_since(since, cx));
        }
    }

    fn turn_to(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match (tab, self.at.clone()) {
            (Tab::Changes, Some(repo)) => self.wish(&Wish::Diff { repo, path: None }, window, cx),
            (Tab::Worktrees, _) if self.tab != Tab::Worktrees => {
                self.before = self.tab;
                self.tab = tab;
                self.stale = Some(Duration::ZERO);
                self.focus.focus(window, cx);
                self.follow(window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    pub fn show(&mut self, target: CodeTarget, window: &mut Window, cx: &mut Context<Self>) {
        let (CodeTarget::File { repo, .. } | CodeTarget::Changes { repo, .. } | CodeTarget::Folder { repo, .. }) =
            &target;
        // A link to a repository means the copy that the user reads, if it is one of this repository.
        let here = self.at.as_ref().filter(|at| *repo == repo.base() && at.base() == *repo);
        let id = here.unwrap_or(repo).clone();
        if let CodeTarget::File { path, .. } = &target
            && path.is_empty()
        {
            return self.browse(&id, window, cx);
        }
        self.choose(&id, window, cx);
        self.settle();
        if let Some(panel) = self.panel().cloned() {
            panel.update(cx, |panel, cx| panel.show(target, true, window, cx));
        }
    }

    /// Shows an open file again, in its copy.
    fn pick_file(&mut self, (repo, path): &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.choose(repo, window, cx);
        self.wish(&Wish::File { repo: repo.clone(), path: path.clone(), at: None }, window, cx);
    }

    /// The last tab takes the place of the one that closes, then the change of the copy.
    fn close_file(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        let on = self.file_on(cx).as_ref() == Some(key);
        self.files.retain(|file| file != key);
        if on {
            match self.files.last().cloned() {
                Some(next) => self.pick_file(&next, window, cx),
                None => self.turn_to(Tab::Changes, window, cx),
            }
        }
        if let Some(held) = self.held.iter().find(|held| held.copy == key.0) {
            held.panel.update(cx, |panel, _| panel.close_file(key));
        }
        cx.notify();
    }

    /// The file on the screen.
    fn file_on(&self, cx: &App) -> Option<Key> {
        match &self.panel()?.read(cx).spot {
            Spot::File(key, _) if self.tab == Tab::File => Some(key.clone()),
            _ => None,
        }
    }

    pub fn can_step(&self, back: bool, cx: &App) -> bool {
        back && self.tab == Tab::Worktrees || self.panel().is_some_and(|panel| panel.read(cx).can_step(back))
    }

    pub fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if back && self.tab == Tab::Worktrees {
            self.tab = self.before;
            self.menu = None;
            self.focus.focus(window, cx);
            self.follow(window, cx);
            cx.notify();
            return true;
        }
        self.panel().cloned().is_some_and(|panel| panel.update(cx, |panel, cx| panel.step(back, window, cx)))
    }

    fn tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let turn = |tab: Tab| Self::choice(cx, move |this, window, cx| this.turn_to(tab, window, cx));
        let here = self.at.as_ref().and_then(|at| self.copy(at)).map_or(0, |copy| copy.files as usize);
        // The list and the pager count the same files, once they are here.
        let changed = self.panel().map(|panel| panel.read(cx).changes.read(cx)).filter(|changes| changes.loaded);
        let changed = changed.map_or(here, |changes| changes.size().0);
        let trees = self.copies.iter().filter(|copy| !copy.main).count();
        let tabs = [
            CodeTab::new("tab-changes", "Changes", changed, self.tab == Tab::Changes).on_click(turn(Tab::Changes)),
            CodeTab::new("tab-worktrees", "Worktrees", trees, self.tab == Tab::Worktrees)
                .on_click(turn(Tab::Worktrees)),
        ];
        let on = self.file_on(cx);
        let files = self.files.iter().enumerate().map(|(index, key)| {
            let (shown, shut) = (key.clone(), key.clone());
            let held = self.held.iter().find(|held| held.copy == key.0);
            let unsaved = held.is_some_and(|held| held.panel.read(cx).is_dirty(key, cx)) || Drafts::has(key, cx);
            FileTab::new(format!("file-{index}"), key.1.clone(), on.as_ref() == Some(key))
                .unsaved(unsaved)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_file(&shown, window, cx)))
                .on_close(cx.listener(move |this, _: &ClickEvent, window, cx| this.close_file(&shut, window, cx)))
        });
        let files = files.collect();
        code_tabs(tabs, files, self.pick(cx), cx).into_any_element()
    }

    /// Why the tab of the changes has nothing to show, and where to look.
    fn no_change(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let changes = self.panel()?.read(cx).changes.read(cx);
        if !changes.loaded || changes.refusal.is_some() || changes.size().0 > 0 {
            return None;
        }
        let since = changes.since;
        let at = self.at.as_ref()?;
        let copy = self.copy(at);
        let is_main = at.base() == *at;
        let committed = since != Since::Start && copy.is_some_and(|copy| copy.files > 0);
        if committed {
            let all = cx.listener(|this, _: &ClickEvent, _, cx| this.see(Since::Start, cx));
            let text = if since == Since::Commit { "Everything is in a commit." } else { "Nothing changed here." };
            let button = Button::new("all-changes", "All changes").on_click(all);
            return Some(code_empty(text, Vec::new(), Some(button), cx).into_any_element());
        }
        let text = match copy.filter(|_| is_main) {
            Some(copy) => format!("Nothing changed on {}.", menus::name_of(copy, cx)),
            None => "Nothing changed here.".into(),
        };
        let others = self.copies.iter().filter(|copy| is_main && !copy.main && !copy.is_over() && copy.files > 0);
        let others = others.enumerate().map(|(index, copy)| {
            let id = copy.id.clone();
            let size = (words::count(copy.files as usize, "file"), copy.added, copy.removed);
            let name = menus::name_of(copy, cx);
            let see = cx.listener(move |this, _: &ClickEvent, window, cx| this.review(&id, window, cx));
            ChangedCopy::new(("changed-copy", index), self.hue(&copy.id, cx), name, size, see)
        });
        let others = others.collect();
        Some(code_empty(text, others, None, cx).into_any_element())
    }

    /// The hue of a repository, by its name.
    fn hue(&self, repo: &RepoId, cx: &App) -> Hsla {
        cx.colors().hues.of(&self.repo_name(repo, cx))
    }

    fn repo_name(&self, repo: &RepoId, cx: &App) -> String {
        cx.replica().repos.get(&repo.base()).map(|repo| repo.name.clone()).unwrap_or_default()
    }

    fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(panel) = self.panel().cloned() else {
            return code_empty("No repo here.", Vec::new(), None, cx).into_any_element();
        };
        let view = || AnyView::from(panel.clone()).cached(StyleRefinement::default().size_full()).into_any_element();
        match self.tab {
            Tab::Worktrees => self.trees(cx),
            Tab::Changes => self.no_change(cx).unwrap_or_else(view),
            Tab::File if matches!(panel.read(cx).spot, Spot::Diff(_)) => {
                let text = if self.here().is_some_and(|held| held.fresh) { "" } else { "Pick a file on the left." };
                code_empty(text, Vec::new(), None, cx).into_any_element()
            }
            Tab::File => view(),
        }
    }
}

impl Focusable for CodePage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let shows_panel = self.tab != Tab::Worktrees;
        let panel = self.panel().filter(|panel| shows_panel && self.has_view(panel.read(cx), cx));
        panel.map_or_else(|| self.focus.clone(), |panel| panel.focus_handle(cx))
    }
}

impl CodePage {
    /// The panel is on the screen, and not the reason why it has nothing to show.
    fn has_view(&self, panel: &CodePanel, cx: &App) -> bool {
        match (self.tab, &panel.spot) {
            (Tab::Changes, _) => panel.changed(cx) > 0,
            (Tab::File, spot) => !matches!(spot, Spot::Diff(_)),
            (Tab::Worktrees, _) => false,
        }
    }
}

impl Render for CodePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.code_page").entered();
        if self.asking.is_none()
            && let Some(wait) = self.stale.take()
        {
            self.load(wait, window, cx);
        }
        if self.tab == Tab::Worktrees {
            self.measure(cx);
        }
        let explorer = self.explorer(cx);
        let field = explorer.as_ref().map(|explorer| explorer.update(cx, |explorer, cx| explorer.field(cx)));
        let left = explorer.filter(|_| self.tab != Tab::Worktrees || self.finding);
        let left = left.map(|left| AnyView::from(left).cached(StyleRefinement::default().size_full()));
        let (tabs, body) = (self.tabs(cx), self.body(cx));
        let root = code_page("code", &self.focus)
            .key_context(keys::CONTEXT)
            .capture_action(cx.listener(|this, _: &go::Close, _, cx| {
                if this.menu.take().is_some() {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &FindFile, window, cx| {
                if let Some(explorer) = this.explorer(cx) {
                    explorer.update(cx, |explorer, cx| explorer.focus_field(window, cx));
                }
            }))
            .child(code_bar(field.unwrap_or_else(|| file_say("", cx)), tabs, cx))
            .child(code_frame(left, body, cx));
        match self.panel().cloned() {
            Some(panel) => panel.update(cx, |panel, cx| panel.with_keys(root, cx)),
            None => root,
        }
    }
}
