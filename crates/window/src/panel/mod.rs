//! The panel beside the thread. It shows one subject of the thread at a time: the code, a pull request or the
//! subagents. It stays hidden until the user opens a subject, and it keeps a history, as in a browser.

pub mod code;
mod diagram;
pub mod diff;
mod head;
pub mod pull;

use crate::{
    agents::TeamRoom,
    client::{Ask as _, News},
    go::{self, Target, TogglePanel},
    questions::{QuestionsPage, asked},
};
use code::{CodePage, CodePanel, CodeTarget, Scope};
use protocol::{Command, PullId, RepoId, Subject, ThreadId, WorkspaceId, replica::Touch};
use pull::PullPanel;
use std::collections::HashMap;
use ui::prelude::*;

/// A view of the panel, with its own buttons in the header.
pub trait PanelView: Render + Focusable {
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
    Team,
    /// What Claude asked in the thread, with the answers.
    Questions,
    Diagram(SharedString),
}

#[derive(Clone, Copy, PartialEq)]
enum Adding {
    What,
    Repo,
    Pull,
}

/// More steps than a user goes back.
const TRAIL: usize = 50;

pub struct Panel {
    owner: Owner,
    open: Option<Key>,
    /// The subjects that the user saw, in order. `at` is the one on the screen.
    trail: Vec<Key>,
    at: usize,
    /// The user opened a file from a page that has no repository of its own.
    has_code: bool,
    /// The subjects that the user closed. The thread keeps them, and they come back when something opens them.
    closed: Vec<Key>,
    /// The panel takes the width of the thread.
    folded: bool,
    code: Option<Entity<CodePanel>>,
    /// The code of a workspace is a page of its own, without the header of the panel.
    page_of_code: Option<Entity<CodePage>>,
    pulls: HashMap<PullId, Entity<PullPanel>>,
    team: Option<Entity<TeamRoom>>,
    questions: Option<Entity<QuestionsPage>>,
    diagram: Option<diagram::Opened>,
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
                closed: Vec::new(),
                open: None,
                trail: Vec::new(),
                at: 0,
                folded: false,
                code: None,
                page_of_code: None,
                pulls: HashMap::new(),
                team: None,
                questions: None,
                diagram: None,
                adding: None,
                focus: cx.focus_handle(),
                _news: cx.subscribe(&client, |_, _, news, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell | Touch::Pull(_))) {
                        cx.notify();
                    }
                }),
            };
            if let Some(key) = this.keys(cx).first().filter(|key| **key != Key::Questions).cloned() {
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

    /// The thread that works in the folder on the page of the code.
    pub fn copy_thread(&self, cx: &App) -> Option<ThreadId> {
        self.page_of_code.as_ref()?.read(cx).thread()
    }

    /// The subjects, in the order of the thread, then the pull request that it opened, then the team once Claude
    /// starts a subagent. All the repositories share one subject.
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
                if let Some(pull) = thread.delivered.as_ref().filter(|pull| cx.replica().pulls.contains_key(*pull)) {
                    add(Key::Pull(pull.clone()));
                }
                if cx.replica().open.get(&thread.id).is_some_and(crate::team::has_any) {
                    add(Key::Team);
                }
                if asked(&thread.id, cx).is_some() {
                    add(Key::Questions);
                }
            }
            Owner::Pull(pull) => add(Key::Pull(pull.clone())),
            Owner::Workspace(_) => {}
        }
        if self.has_code {
            add(Key::Code);
        }
        keys.retain(|key| !self.closed.contains(key));
        keys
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

    /// Makes the view of a subject the first time that the user opens it, and points it at the subject.
    fn make(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            Key::Code => {
                if let Owner::Workspace(workspace) = &self.owner {
                    if self.page_of_code.is_none() {
                        self.page_of_code = Some(CodePage::new(workspace.clone(), window, cx));
                    }
                } else if self.code.is_none() {
                    let scope = Scope { page: self.page(), repos: self.repos(cx), thread: self.thread(), copy: None };
                    self.code = Some(CodePanel::new(scope, window, cx));
                }
            }
            Key::Pull(pull) => {
                if !self.pulls.contains_key(pull) {
                    let view = PullPanel::new(pull.clone(), self.thread(), window, cx);
                    self.pulls.insert(pull.clone(), view);
                }
            }
            Key::Diagram(text) => self.make_diagram(text, cx),
            Key::Questions => {
                if self.questions.is_none()
                    && let Some(thread) = self.thread()
                {
                    self.questions = Some(QuestionsPage::of_thread(thread, window, cx));
                }
            }
            Key::Team => {
                if self.team.is_none()
                    && let Some(thread) = self.thread()
                {
                    self.team = Some(TeamRoom::new(thread, window, cx));
                }
            }
        }
    }

    /// Shows a subject, and writes it in the history.
    fn select(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        self.closed.retain(|closed| *closed != key);
        self.make(&key, window, cx);
        if self.open.as_ref() != Some(&key) {
            self.trail.truncate(self.at + 1);
            self.trail.push(key.clone());
            if self.trail.len() > TRAIL {
                self.trail.remove(0);
            }
            self.at = self.trail.len() - 1;
        }
        self.open = Some(key);
        cx.notify();
    }

    /// The history of the subject on the screen comes first, then the history of the subjects.
    fn can_walk(&self, back: bool, cx: &App) -> bool {
        let inner = match &self.open {
            Some(Key::Code) => match &self.page_of_code {
                Some(page) => page.read(cx).can_step(back, cx),
                None => self.code.as_ref().is_some_and(|code| code.read(cx).can_step(back)),
            },
            Some(Key::Pull(pull)) => self.pulls.get(pull).is_some_and(|view| view.read(cx).can_step(back)),
            _ => false,
        };
        inner || if back { self.at > 0 } else { self.at + 1 < self.trail.len() }
    }

    fn walk(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let stepped = match &self.open {
            Some(Key::Code) => match self.page_of_code.clone() {
                Some(page) => page.update(cx, |page, cx| page.step(back, window, cx)),
                None => self.code.clone().is_some_and(|code| code.update(cx, |code, cx| code.step(back, window, cx))),
            },
            Some(Key::Pull(pull)) => self
                .pulls
                .get(pull)
                .cloned()
                .is_some_and(|view| view.update(cx, |view, cx| view.step(back, window, cx))),
            _ => false,
        };
        if stepped {
            cx.notify();
            return true;
        }
        let at = if back { self.at.checked_sub(1) } else { Some(self.at + 1) };
        let Some((at, key)) = at.and_then(|at| Some((at, self.trail.get(at)?.clone()))) else { return false };
        self.at = at;
        self.make(&key, window, cx);
        self.open = Some(key);
        self.focus_handle(cx).focus(window, cx);
        cx.notify();
        true
    }

    pub fn set_folded(&mut self, folded: bool, cx: &mut Context<Self>) {
        if self.folded != folded {
            self.folded = folded;
            cx.notify();
        }
    }

    /// `shown` says that the user sees the panel already.
    pub fn show(&mut self, target: Target, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let code = match target {
            Target::Pull { pull, path, line } => {
                self.select(Key::Pull(pull.clone()), window, cx);
                if let Some(view) = self.pulls.get(&pull) {
                    view.update(cx, |view, cx| view.show(path, line, window, cx));
                }
                return;
            }
            Target::File { repo, path, line } => CodeTarget::File { repo, path, line },
            Target::Changes { repo, path, turn } => CodeTarget::Changes { repo, path, turn },
            Target::Folder { repo, folder } => CodeTarget::Folder { repo, folder },
            Target::Diagram(text) => return self.show_diagram(text, shown, window, cx),
            Target::Team | Target::Agent(_) => {
                self.select(Key::Team, window, cx);
                let call = if let Target::Agent(call) = target { Some(call) } else { None };
                if let Some(team) = &self.team {
                    team.update(cx, |team, cx| team.pick(call, window, cx));
                }
                return;
            }
            Target::Answer(question) => {
                self.select(Key::Team, window, cx);
                if let Some(team) = &self.team {
                    team.update(cx, |team, cx| team.answer(&question, window, cx));
                }
                return;
            }
            _ => return,
        };
        self.has_code = true;
        let browsing = shown && self.open == Some(Key::Code);
        self.select(Key::Code, window, cx);
        if let Some(page) = &self.page_of_code {
            return page.update(cx, |page, cx| page.show(code, window, cx));
        }
        if let Some(view) = &self.code {
            view.update(cx, |view, cx| view.show(code, browsing, window, cx));
        }
    }

    fn add(&mut self, subject: Subject, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        self.reveal(key, shown, window, cx);
    }

    /// Shows a subject, and the panel if it is hidden.
    fn reveal(&mut self, key: Key, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.select(key, window, cx);
        if !shown && !matches!(self.owner, Owner::Workspace(_)) {
            window.dispatch_action(Box::new(TogglePanel), cx);
        }
    }

    /// The cross of a subject takes it out of the head of the page. If the panel shows it, the next subject takes its place, and
    /// the panel hides when none is left.
    fn close_subject(&mut self, key: Key, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.closed.push(key.clone());
        self.trail.retain(|seen| *seen != key);
        let open = self.open.clone();
        self.at = self
            .trail
            .iter()
            .rposition(|seen| Some(seen) == open.as_ref())
            .unwrap_or(self.trail.len().saturating_sub(1));
        if self.open.as_ref() == Some(&key) {
            self.open = None;
            match self.keys(cx).first().cloned() {
                Some(next) => self.select(next, window, cx),
                None if shown => {
                    // The cross had the keyboard and leaves the screen, so the action starts from the panel.
                    self.focus.focus(window, cx);
                    window.dispatch_action(Box::new(TogglePanel), cx);
                }
                None => {}
            }
        }
        cx.notify();
    }

    /// A click on a subject shows it. A second click on the subject on the screen hides the panel.
    fn pick(&mut self, key: Key, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.open.as_ref() == Some(&key);
        if shown && here && !matches!(self.owner, Owner::Workspace(_)) {
            return window.dispatch_action(Box::new(TogglePanel), cx);
        }
        self.reveal(key, shown, window, cx);
    }

    fn actions(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        fn of<V: PanelView>(view: Option<&Entity<V>>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
            view.map(|view| view.update(cx, |view, cx| view.actions(window, cx))).unwrap_or_default()
        }
        match &self.open {
            Some(Key::Code) => of(self.code.as_ref(), window, cx),
            Some(Key::Pull(pull)) => of(self.pulls.get(pull), window, cx),
            Some(Key::Team) => of(self.team.as_ref(), window, cx),
            Some(Key::Diagram(_)) => self.diagram_actions(cx),
            Some(Key::Questions) | None => Vec::new(),
        }
    }

    fn view(&self) -> Option<AnyView> {
        match self.open.as_ref()? {
            Key::Code => self.page_of_code.clone().map(AnyView::from).or_else(|| self.code.clone().map(AnyView::from)),
            Key::Pull(pull) => self.pulls.get(pull).cloned().map(AnyView::from),
            Key::Team => self.team.clone().map(AnyView::from),
            Key::Diagram(_) => self.diagram_view().map(AnyView::from),
            Key::Questions => self.questions.clone().map(AnyView::from),
        }
    }

    /// Escape hides the panel, or leaves the diagram that fills it. The files of the workspace are a page of their own: Escape goes on.
    fn close(&mut self, _: &go::Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.leave_diagram(window, cx) {
            return;
        }
        if matches!(self.owner, Owner::Workspace(_)) {
            return cx.propagate();
        }
        window.dispatch_action(Box::new(TogglePanel), cx);
    }

    /// The view of a pull request, once the panel showed it.
    pub fn pull(&self, pull: &PullId) -> Option<Entity<PullPanel>> {
        self.pulls.get(pull).cloned()
    }

    /// The panel of a pull request shows it, and not what a link opened over it.
    pub fn shows_pull(&self) -> bool {
        matches!((&self.owner, &self.open), (Owner::Pull(pull), Some(Key::Pull(open))) if pull == open)
    }

    pub fn show_pull(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Owner::Pull(pull) = &self.owner
            && !self.shows_pull()
        {
            self.select(Key::Pull(pull.clone()), window, cx);
        }
    }

    fn back(&mut self, _: &go::Back, window: &mut Window, cx: &mut Context<Self>) {
        if !self.walk(true, window, cx) {
            cx.propagate();
        }
    }
}

impl Focusable for Panel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.open {
            Some(Key::Code) => match &self.page_of_code {
                Some(page) => Some(page.focus_handle(cx)),
                None => self.code.as_ref().map(|view| view.focus_handle(cx)),
            },
            Some(Key::Pull(pull)) => self.pulls.get(pull).map(|view| view.focus_handle(cx)),
            Some(Key::Team) => self.team.as_ref().map(|view| view.focus_handle(cx)),
            Some(Key::Diagram(_)) => self.diagram_view().map(|view| view.focus_handle(cx)),
            Some(Key::Questions) => self.questions.as_ref().map(|view| view.focus_handle(cx)),
            None => None,
        }
        .unwrap_or_else(|| self.focus.clone())
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.panel").entered();
        if self.open.is_none()
            && let Some(key) = self.keys(cx).first().cloned()
        {
            self.select(key, window, cx);
        }
        let has_head = self.page_of_code.is_none() || self.open != Some(Key::Code);
        let head = has_head.then(|| self.head(window, cx));
        let content = match self.view() {
            Some(view) => view.cached(StyleRefinement::default().size_full()).into_any_element(),
            None if !self.closed.is_empty() => {
                Empty::new(Icon::Layers, "No subject open", "The thread keeps the ones you closed.")
                    .child(Button::new("open-subjects", "Show subjects").on_click(cx.listener(
                        |this, _: &ClickEvent, window, cx| {
                            this.closed.clear();
                            if let Some(key) = this.keys(cx).first().cloned() {
                                this.select(key, window, cx);
                            }
                        },
                    )))
                    .into_any_element()
            }
            None => Empty::new(Icon::Layers, "No subject yet", "Add a repo or a PR to the thread. It shows here.")
                .child(Button::new("first-subject", "Add subject").before(Icon::Plus).on_click(cx.listener(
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
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::back))
            .col()
            .size_full()
            .children(head)
            .child(div().flex_1().min_h_0().child(content))
    }
}
