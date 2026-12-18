//! The right panel: one tab for each subject of the thread. The tabs come from the thread, so nothing
//! is open without a reason.

pub mod code;
pub mod diff;
pub mod pull;
pub mod terminal;

use crate::{
    client::{Ask as _, News},
    go::Target,
};
use code::{CodePanel, CodeTarget, Scope};
use protocol::{Command, PullId, RepoId, Subject, ThreadId, WorkspaceId, replica::Touch};
use pull::PullPanel;
use std::collections::{HashMap, HashSet};
use terminal::TerminalPanel;
use ui::prelude::*;

/// The keys of the code and of the terminals. They win over those of the app in their own views.
/// A view with its own buttons at the end of the tabs.
pub trait PanelTab: Render + Focusable {
    fn actions(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Owner {
    Thread(ThreadId),
    Pull(PullId),
    Workspace(Option<WorkspaceId>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Code,
    Pull(PullId),
    Terminal,
}

#[derive(Clone, Copy, PartialEq)]
enum Adding {
    What,
    Repo,
    Pull,
}

pub struct Panel {
    owner: Owner,
    open: Option<Key>,
    /// The user opened a terminal in this panel.
    has_terminal: bool,
    /// The user opened a file from a page that has no repository of its own.
    has_code: bool,
    /// The tabs that the user closed. A link or a key that opens one of them shows it again.
    closed: HashSet<Key>,
    code: Option<Entity<CodePanel>>,
    pulls: HashMap<PullId, Entity<PullPanel>>,
    terminal: Option<Entity<TerminalPanel>>,
    adding: Option<Adding>,
    focus: FocusHandle,
    _news: Subscription,
}

impl Panel {
    pub fn new(owner: Owner, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let mut this = Self {
                has_code: matches!(owner, Owner::Workspace(_)),
                owner,
                open: None,
                has_terminal: false,
                closed: HashSet::new(),
                code: None,
                pulls: HashMap::new(),
                terminal: None,
                adding: None,
                focus: cx.focus_handle(),
                _news: cx.subscribe(&client, |_, _, news, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell | Touch::Pull(_))) {
                        cx.notify();
                    }
                }),
            };
            if let Some(key) = this.keys(cx).first().cloned() {
                this.select(key, window, cx);
            }
            this
        })
    }

    fn thread(&self) -> Option<ThreadId> {
        match &self.owner {
            Owner::Thread(thread) => Some(thread.clone()),
            _ => None,
        }
    }

    fn page(&self) -> Target {
        match &self.owner {
            Owner::Thread(thread) => Target::Thread(thread.clone()),
            Owner::Pull(pull) => Target::Review(pull.clone()),
            Owner::Workspace(_) => Target::Files,
        }
    }

    /// The tabs, in the order of the subjects. All the repositories share one tab.
    fn keys(&self, cx: &App) -> Vec<Key> {
        let mut keys = Vec::new();
        let mut add = |key: Key| {
            if !keys.contains(&key) {
                keys.push(key);
            }
        };
        match &self.owner {
            Owner::Thread(thread) => {
                let Some(thread) = cx.replica().threads.get(thread) else { return keys };
                for subject in &thread.subjects {
                    add(match subject {
                        Subject::Repo { .. } => Key::Code,
                        Subject::Pull { pull } => Key::Pull(pull.clone()),
                    });
                }
            }
            Owner::Pull(pull) => add(Key::Pull(pull.clone())),
            Owner::Workspace(_) => {}
        }
        if self.has_code {
            add(Key::Code);
        }
        if self.has_terminal {
            add(Key::Terminal);
        }
        keys.retain(|key| !self.closed.contains(key));
        keys
    }

    /// Hides the tab. Its view stays, so a file that is not saved keeps its changes.
    fn close(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        if key == Key::Terminal {
            self.has_terminal = false;
        }
        self.closed.insert(key.clone());
        if self.open.as_ref() == Some(&key) {
            self.open = None;
            if let Some(next) = self.keys(cx).first().cloned() {
                self.select(next, window, cx);
            }
        }
        cx.notify();
    }

    fn repos(&self, cx: &App) -> Vec<RepoId> {
        let replica = cx.replica();
        match &self.owner {
            Owner::Thread(thread) => {
                let Some(thread) = replica.threads.get(thread) else { return Vec::new() };
                let place =
                    |repo: &RepoId| replica.repos.get(repo).map_or_else(|| repo.clone(), |r| thread.place_of(r));
                thread.repos().map(place).collect()
            }
            Owner::Pull(pull) => replica.pulls.get(pull).and_then(|pull| pull.repo.clone()).into_iter().collect(),
            Owner::Workspace(workspace) => workspace
                .as_ref()
                .and_then(|workspace| replica.workspaces.get(workspace))
                .map(|workspace| workspace.repos.clone())
                .unwrap_or_default(),
        }
    }

    /// Makes the view of a tab the first time that the user opens it.
    fn select(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        self.closed.remove(&key);
        match &key {
            Key::Code => {
                if self.code.is_none() {
                    let scope = Scope { page: self.page(), repos: self.repos(cx), thread: self.thread() };
                    self.code = Some(CodePanel::new(scope, window, cx));
                }
            }
            Key::Pull(pull) => {
                if !self.pulls.contains_key(pull) {
                    let view = PullPanel::new(pull.clone(), self.thread(), window, cx);
                    self.pulls.insert(pull.clone(), view);
                }
            }
            Key::Terminal => {
                self.has_terminal = true;
                if self.terminal.is_none() {
                    self.terminal = Some(TerminalPanel::new(self.repos(cx).first().cloned(), window, cx));
                }
            }
        }
        self.open = Some(key);
        cx.notify();
    }

    pub fn show(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let code = match target {
            Target::Pull { pull, path, line } => {
                self.select(Key::Pull(pull.clone()), window, cx);
                if let Some(view) = self.pulls.get(&pull) {
                    view.update(cx, |view, cx| view.show(path, line, window, cx));
                }
                return;
            }
            Target::File { repo, path, line } => CodeTarget::File { repo, path, line },
            Target::Changes { repo, path } => CodeTarget::Changes { repo, path },
            Target::Folder { repo, folder } => CodeTarget::Folder { repo, folder },
            _ => return,
        };
        self.has_code = true;
        self.select(Key::Code, window, cx);
        if let Some(view) = &self.code {
            view.update(cx, |view, cx| view.show(code, window, cx));
        }
    }

    fn add(&mut self, subject: Subject, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = None;
        let Some(thread) = self.thread() else { return };
        let key = match &subject {
            Subject::Repo { .. } => Key::Code,
            Subject::Pull { pull } => Key::Pull(pull.clone()),
        };
        if let Subject::Pull { pull } = &subject
            && cx.replica().pulls.get(pull).is_some_and(|pull| pull.review.thread.is_some())
        {
            cx.command(Command::JoinReview { pull: pull.clone(), thread: thread.clone() });
        }
        cx.command(Command::AddSubject { thread, subject });
        self.select(key, window, cx);
    }

    fn add_menu(&self, adding: Adding, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let step = |next: Adding| {
            let this = this.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.adding = Some(next);
                    cx.notify();
                });
            }
        };
        let add = |subject: Subject| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.add(subject.clone(), window, cx));
            }
        };
        let terminal = {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.adding = None;
                    this.select(Key::Terminal, window, cx);
                });
            }
        };
        let replica = cx.replica();
        let thread = self.thread().and_then(|thread| replica.threads.get(&thread));
        let has = |subject: &Subject| thread.is_some_and(|thread| thread.subjects.contains(subject));
        match adding {
            Adding::What => {
                let mut menu = Menu::new("add").width(232.).title("Ajouter à ce fil");
                if thread.is_some() {
                    menu = menu.item("Un repo", step(Adding::Repo)).icon(Icon::Repo);
                    menu = menu.item("Une PR et sa review", step(Adding::Pull)).icon(Icon::Pull);
                }
                menu.item("Un terminal", terminal).icon(Icon::Terminal)
            }
            Adding::Repo => {
                let mut menu = Menu::new("add-repo").width(260.).title("Quel repo ?");
                let workspace = thread.and_then(|thread| replica.workspaces.get(&thread.workspace));
                for repo in workspace.iter().flat_map(|w| &w.repos).filter_map(|repo| replica.repos.get(repo)) {
                    let subject = Subject::Repo { repo: repo.id.clone() };
                    let on = has(&subject);
                    menu = menu.item(repo.name.clone(), add(subject)).checked(on);
                }
                menu
            }
            Adding::Pull => {
                let mut menu = Menu::new("add-pull").width(340.).title("Quelle PR ?");
                let mut pulls: Vec<_> = replica.pulls.values().collect();
                pulls.retain(|pull| pull.state == protocol::PullState::Open);
                pulls.sort_by_key(|pull| std::cmp::Reverse(pull.updated_at));
                for pull in pulls.into_iter().take(10) {
                    let subject = Subject::Pull { pull: pull.id.clone() };
                    let on = has(&subject);
                    menu = menu
                        .item(format!("#{}, {}", pull.number, pull.title), add(subject))
                        .detail(pull.slug.clone())
                        .checked(on);
                }
                menu
            }
        }
    }

    fn actions(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        fn of<V: PanelTab>(view: Option<&Entity<V>>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
            view.map(|view| view.update(cx, |view, cx| view.actions(window, cx))).unwrap_or_default()
        }
        match &self.open {
            Some(Key::Code) => of(self.code.as_ref(), window, cx),
            Some(Key::Pull(pull)) => of(self.pulls.get(pull), window, cx),
            Some(Key::Terminal) => of(self.terminal.as_ref(), window, cx),
            None => Vec::new(),
        }
    }

    fn view(&self) -> Option<AnyView> {
        match self.open.as_ref()? {
            Key::Code => self.code.clone().map(AnyView::from),
            Key::Pull(pull) => self.pulls.get(pull).cloned().map(AnyView::from),
            Key::Terminal => self.terminal.clone().map(AnyView::from),
        }
    }

    fn tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let keys = self.keys(cx);
        if self.open.as_ref().is_none_or(|open| !keys.contains(open)) {
            self.open = None;
            if let Some(key) = keys.first().cloned() {
                self.select(key, window, cx);
            }
        }
        let selected = keys.iter().position(|key| Some(key) == self.open.as_ref()).unwrap_or(0);
        let mut tabs = Tabs::new("panel-tabs", selected);
        for key in keys {
            let (glyph, label) = match &key {
                Key::Code => (Icon::Folder, "Code".to_string()),
                Key::Pull(pull) => {
                    let number = cx.replica().pulls.get(pull).map_or(0, |pull| pull.number);
                    (Icon::Pull, format!("PR #{number}"))
                }
                Key::Terminal => (Icon::Terminal, "Terminal".into()),
            };
            let changed = match (&key, &self.code) {
                (Key::Code, Some(code)) => code.read(cx).changed(cx),
                _ => 0,
            };
            let shut = key.clone();
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| this.select(key.clone(), window, cx));
            let close = cx.listener(move |this, _: &ClickEvent, window, cx| this.close(shut.clone(), window, cx));
            let tab = Tab::new(glyph, label, pick).on_close(close);
            tabs = tabs.tab(if changed > 0 { tab.count(changed) } else { tab });
        }
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.adding = this.adding.is_none().then_some(Adding::What);
            cx.notify();
        });
        let close = {
            let this = cx.weak_entity();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.adding = None;
                    cx.notify();
                });
            }
        };
        let menu = self.adding.map(|adding| floating(Place::Below, self.add_menu(adding, cx), close));
        let add = div()
            .relative()
            .child(Button::icon("add-subject", Icon::Plus, "Ajouter à ce fil").on_click(toggle))
            .children(menu);
        tabs.after(add).children(self.actions(window, cx))
    }
}

impl Focusable for Panel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.open {
            Some(Key::Code) => self.code.as_ref().map(|view| view.focus_handle(cx)),
            Some(Key::Pull(pull)) => self.pulls.get(pull).map(|view| view.focus_handle(cx)),
            Some(Key::Terminal) => self.terminal.as_ref().map(|view| view.focus_handle(cx)),
            None => None,
        }
        .unwrap_or_else(|| self.focus.clone())
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.panel").entered();
        let tabs = self.tabs(window, cx);
        let content = match self.view() {
            Some(view) => view.cached(StyleRefinement::default().size_full()).into_any_element(),
            None if !self.closed.is_empty() => {
                Empty::new(Icon::Layers, "Les onglets sont fermés", "Un lien vers le code ou une PR les rouvre.")
                    .child(Button::new("reopen-tabs", "Rouvrir les onglets").on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.closed.clear();
                            if let Some(first) = this.keys(cx).first().cloned() {
                                this.select(first, window, cx);
                            }
                        },
                    )))
                    .into_any_element()
            }
            None => Empty::new(
                Icon::Layers,
                "Ce fil n’a pas encore de sujet",
                "Ajoute un repo ou une PR. Chaque sujet ouvre un onglet ici.",
            )
            .child(Button::new("first-subject", "Ajouter un sujet").before(Icon::Plus).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    this.adding = Some(Adding::What);
                    cx.notify();
                },
            )))
            .into_any_element(),
        };
        div()
            .id("panel")
            .track_focus(&self.focus)
            .col()
            .size_full()
            .child(tabs)
            .child(div().flex_1().min_h_0().child(content))
    }
}
