//! The work of Claude on a ticket: its steps, and for each one the result beside its part of the conversation.

mod again;
mod lead;
mod plan;
mod pull;
mod result;
mod say;

pub use lead::question;
pub use pull::{line as pull_line, of as pull_of};
pub use say::{name, short};

use crate::{
    agents::TeamRoom,
    client::{Ask as _, News, about},
    crew,
    go::{self, Target},
    panel::{
        Owner, Panel,
        code::{
            Scope, Wish,
            changes::{Changes, Since},
            diff::Diff,
        },
        pull::OpenMenu,
    },
    questions::{QuestionsPage, asked},
    thread::{
        ThreadView,
        composer::ComposerEvent,
        part::{Part, Shows},
    },
};
use gpui_kit::component::WindowExt as _;
use plan::Edited;
use protocol::{
    CheckpointId, Command, Gives, PullId, Query, Reply, RepoId, StepState, ThreadId, Work, WorkId, WorkStep,
    replica::Touch,
};
use std::{collections::HashMap, rc::Rc};
use ui::prelude::*;

/// The share of the conversation.
const SPLIT: f32 = 0.36;

#[derive(Clone, Debug, PartialEq)]
enum Tab {
    Ticket,
    /// The key of the step.
    Step(String),
}

/// What is at the right of the conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Beside {
    Result,
    /// A file or a pull request that a link of the conversation opened.
    Panel,
    Agents,
    Questions,
}

/// The change of the work, and the repositories that it reads.
struct Code {
    repos: Vec<RepoId>,
    changes: Entity<Changes>,
    diff: Entity<Diff>,
    _heard: [Subscription; 3],
}

pub struct StepsView {
    work: WorkId,
    /// The conversation of the work. Its view asks this page for its lead while it draws, so the page keeps the id.
    id: ThreadId,
    thread: Entity<ThreadView>,
    /// Without a choice of the user, the page follows Claude.
    picked: Option<Tab>,
    /// The place of the step to show, once the engine has the new steps.
    wanted: Option<usize>,
    /// All the steps in the conversation, not only the one of the tab.
    whole: bool,
    beside: Beside,
    code: Option<Code>,
    /// The step whose last correction shows alone, and the files before it.
    corrected: Option<(String, CheckpointId)>,
    panel: Option<Entity<Panel>>,
    questions: Option<Entity<QuestionsPage>>,
    team: Option<Entity<TeamRoom>>,
    edited: Option<Edited>,
    adding: bool,
    /// The menu of the people who can read the pull request.
    readers: OpenMenu<PullId>,
    /// The texts of the steps of the app, by their key.
    tasks: HashMap<String, SharedString>,
    split: f32,
    focus: FocusHandle,
    _heard: [Subscription; 4],
}

impl StepsView {
    pub fn new(work: WorkId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let id = cx.replica().works.get(&work).map(|work| work.thread.clone()).unwrap_or_default();
        let thread = ThreadView::new(id.clone(), window, cx);
        cx.new(|cx| {
            let client = cx.client();
            let composer = thread.read(cx).composer.clone();
            let heard = [
                cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| this.hear(news, window, cx)),
                cx.subscribe_in(&composer, window, |this: &mut Self, _, event: &ComposerEvent, window, cx| {
                    this.follow_message(event, window, cx);
                }),
                cx.observe_global_in::<again::Soon>(window, |this: &mut Self, window, cx| {
                    this.refresh(window, cx);
                    this.thread.update(cx, |_, cx| cx.notify());
                }),
                cx.on_release(|this: &mut Self, cx| this.keep_now(cx)),
            ];
            let mut this = Self {
                work,
                id,
                thread,
                picked: None,
                wanted: None,
                whole: false,
                beside: Beside::Result,
                code: None,
                corrected: None,
                panel: None,
                questions: None,
                team: None,
                edited: None,
                adding: false,
                readers: OpenMenu::new(cx),
                tasks: HashMap::new(),
                split: SPLIT,
                focus: cx.focus_handle(),
                _heard: heard,
            };
            this.learn(cx);
            this.refresh(window, cx);
            this
        })
    }

    pub fn id(&self) -> &WorkId {
        &self.work
    }

    pub fn show_step(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        let step = self.shown(cx).and_then(|work| work.steps.get(step)).map(|step| step.key.clone());
        if let Some(step) = step {
            self.pick(Tab::Step(step), window, cx);
        }
    }

    /// The page draws the ticket at the right of the conversation.
    pub fn on_ticket(&self) -> bool {
        self.picked == Some(Tab::Ticket) && self.beside == Beside::Result
    }

    pub fn thread(&self) -> &Entity<ThreadView> {
        &self.thread
    }

    fn shown<'a>(&self, cx: &'a App) -> Option<&'a Work> {
        again::soon(&self.work, cx).or_else(|| cx.replica().works.get(&self.work))
    }

    /// The step of the open tab. The tab of the ticket has none.
    fn at<'a>(&self, cx: &'a App) -> Option<&'a WorkStep> {
        let work = self.shown(cx)?;
        match &self.picked {
            Some(Tab::Ticket) => None,
            Some(Tab::Step(key)) => work.step(key).or_else(|| say::followed(work)),
            None => say::followed(work),
        }
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        let is_mine = match news {
            News::Loaded | News::Touch(Touch::Shell) => true,
            News::Touch(Touch::Work(work)) => *work == self.work,
            News::Touch(Touch::Pull(pull)) => self
                .shown(cx)
                .is_some_and(|work| work.steps.iter().filter_map(WorkStep::shown).any(|it| it.pulls.contains(pull))),
            news => about(news, self.thread.read(cx).id()),
        };
        if matches!(news, News::Loaded) {
            self.learn(cx);
        }
        // The other news come before the engine has the new steps.
        if matches!(news, News::Touch(Touch::Work(_))) && is_mine {
            again::follow(&self.work, cx);
            self.pick_wanted(cx);
        }
        if is_mine {
            self.refresh(window, cx);
        }
    }

    fn pick_wanted(&mut self, cx: &App) {
        let Some((wanted, work)) = self.wanted.take().zip(self.shown(cx)) else { return };
        let planned = work.steps.iter().filter(|step| step.state == StepState::Waiting).nth(wanted);
        self.picked = planned.map(|step| Tab::Step(step.key.clone()));
    }

    /// A message about the ticket goes to the step where Claude is, so the answer shows among all the steps.
    fn follow_message(&mut self, event: &ComposerEvent, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, ComposerEvent::Send { .. }) && self.picked == Some(Tab::Ticket) && !self.whole {
            self.whole = true;
            self.refresh(window, cx);
        }
    }

    fn learn(&mut self, cx: &mut Context<Self>) {
        let answer = cx.ask(Query::Prompts);
        cx.spawn(async move |this, cx| {
            let Ok(Reply::Prompts(prompts)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                let tasks = prompts.into_iter().map(|prompt| (prompt.key, prompt.general.unwrap_or(prompt.original)));
                this.tasks = tasks.map(|(key, text)| (key, SharedString::from(text.trim().to_string()))).collect();
                this.tell_part(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn task(&self, step: &WorkStep) -> SharedString {
        match step.model.prompt.trim() {
            "" => self.tasks.get(&format!("step_{}", step.model.id)).cloned().unwrap_or_default(),
            own => own.to_string().into(),
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(work) = self.shown(cx) else { return cx.notify() };
        let has_code = work.steps.iter().any(|step| step.runs > 0 && step.model.gives == Gives::Code);
        if has_code {
            self.read_code(window, cx);
            self.leave_correction(cx);
        }
        self.edit(window, cx);
        self.tell_part(cx);
        cx.notify();
    }

    /// The change is read once for the tab and for its page. A work that moves to its own folder reads it there.
    fn read_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id.clone();
        let replica = cx.replica();
        let Some(thread) = replica.threads.get(&id) else { return };
        let place = |repo: &RepoId| replica.repos.get(repo).map_or_else(|| repo.clone(), |repo| thread.place_of(repo));
        let repos: Vec<RepoId> = thread.repos().map(place).collect();
        if self.code.as_ref().is_some_and(|code| code.repos == repos) {
            return;
        }
        let page = self.shown(cx).map_or(Target::Tickets, |work| Target::Ticket(work.ticket.clone()));
        let scope = Rc::new(Scope { page, repos: repos.clone(), thread: Some(id.clone()), copy: None });
        let changes = Changes::new(Some(id), repos.clone(), cx);
        changes.update(cx, |changes, cx| changes.set_since(Since::Start, cx));
        let diff = Diff::new(scope, changes.clone(), window, cx);
        let heard = [
            cx.observe(&changes, |_, _, cx| cx.notify()),
            cx.observe(&diff, |_, _, cx| cx.notify()),
            cx.subscribe_in(&diff, window, |_, diff, wish: &Wish, window, cx| match wish {
                Wish::File { repo, path, at } => {
                    let file = Target::File { repo: repo.clone(), path: path.clone(), line: at.map(|(line, _)| line) };
                    window.dispatch_action(Box::new(go::Go(file)), cx);
                }
                Wish::Diff { repo, path: Some(path) } => {
                    diff.update(cx, |diff, cx| diff.show(Some((repo.clone(), path.clone())), cx));
                }
                _ => {}
            }),
        ];
        self.code = Some(Code { repos, changes, diff, _heard: heard });
    }

    /// The conversation shows the part of the open tab.
    fn tell_part(&mut self, cx: &mut Context<Self>) {
        let Some(work) = self.shown(cx) else { return };
        let step = self.at(cx);
        let now = work.now().map(|now| &now.key);
        let only = step.filter(|_| !self.whole);
        let shows = match only {
            _ if self.whole => Shows::All,
            Some(step) => Shows::Step(step.key.clone()),
            None => Shows::Ticket,
        };
        let here = match only {
            Some(step) => Some(&step.key) == now || work.is_done(),
            None => self.whole,
        };
        let (view, opener) = (cx.weak_entity(), cx.weak_entity());
        let part = Part {
            here,
            hint: say::hint(work, only, shows == Shows::Ticket, cx),
            task: only.filter(|step| step.runs > 0).map(|step| self.task(step)).unwrap_or_default(),
            shows,
            lead: Rc::new(move |cx| view.update(cx, |this, cx| this.lead(cx)).ok().flatten()),
            open: Rc::new(move |key, window, cx| {
                let _ = opener.update(cx, |this, cx| this.see(key, window, cx));
            }),
        };
        self.thread.update(cx, |thread, cx| thread.set_part(part, cx));
    }

    fn pick(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        self.whole = false;
        self.open_tab(Some(tab), window, cx);
    }

    /// The result of a step, while the conversation keeps all the steps.
    fn see(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(Some(Tab::Step(key.into())), window, cx);
    }

    /// The step where Claude is. The page follows it from there.
    fn go_to_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(None, window, cx);
    }

    fn open_tab(&mut self, tab: Option<Tab>, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_now(cx);
        (self.picked, self.wanted, self.beside) = (tab, None, Beside::Result);
        self.refresh(window, cx);
    }

    fn turn(&mut self, beside: Beside, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_to(if self.beside == beside { Beside::Result } else { beside }, window, cx);
    }

    fn turn_to(&mut self, beside: Beside, window: &mut Window, cx: &mut Context<Self>) {
        self.beside = beside;
        if beside == Beside::Agents && self.team.is_none() {
            self.team = Some(TeamRoom::new(self.id.clone(), window, cx));
        }
        if beside == Beside::Questions && self.questions.is_none() {
            self.questions = Some(QuestionsPage::of_thread(self.id.clone(), window, cx));
        }
        cx.notify();
    }

    /// Opens a file, a pull request or an agent beside the conversation.
    pub fn show(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if let Target::Team | Target::Agent(_) = target {
            self.turn_to(Beside::Agents, window, cx);
            if let (Some(team), Target::Agent(call)) = (&self.team, target) {
                team.update(cx, |team, cx| team.pick(Some(call), window, cx));
            }
            return;
        }
        let shown = self.beside == Beside::Panel;
        self.beside = Beside::Panel;
        let thread = self.id.clone();
        let panel = self.panel.get_or_insert_with(|| Panel::new(Owner::Thread(thread), window, cx)).clone();
        panel.update(cx, |panel, cx| panel.show(target, shown, window, cx));
        cx.notify();
    }

    /// The panel gives its place back to the result.
    pub fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.beside = if self.beside == Beside::Panel { Beside::Result } else { Beside::Panel };
        match (&self.panel, self.beside) {
            (None, Beside::Panel) => return self.show(Target::Team, window, cx),
            (Some(panel), Beside::Panel) => panel.focus_handle(cx).focus(window, cx),
            _ => self.thread.focus_handle(cx).focus(window, cx),
        }
        cx.notify();
    }

    pub fn chips(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(open) = cx.replica().open.get(self.thread.read(cx).id()) else { return Vec::new() };
        let agents = crate::team::of(open).len();
        let answers = asked(self.thread.read(cx).id(), cx);
        let chip = |id: &'static str, glyph, name: &'static str, detail: String, beside, cx: &mut Context<Self>| {
            SubjectChip::new(id, glyph, name)
                .detail(Some(detail))
                .lit(self.beside == beside)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.turn(beside, window, cx)))
                .into_any_element()
        };
        let mut chips = Vec::new();
        if agents > 0 {
            chips.push(chip("work-agents", Icon::Agents, "Agents", agents.to_string(), Beside::Agents, cx));
        }
        if let Some(answers) = answers {
            chips.push(chip("work-questions", Icon::Ask, "Questions", answers, Beside::Questions, cx));
        }
        chips
    }

    /// The branch that has the work.
    pub fn branch(&self, cx: &App) -> Option<String> {
        let opened = self.shown(cx).and_then(|work| pull::of(work, cx)).map(|pull| pull.head.branch.clone());
        opened.or_else(|| {
            let changes = self.code.as_ref()?.changes.read(cx);
            changes.repos.iter().find_map(|repo| repo.branch.clone())
        })
    }

    pub fn can_end(&self, cx: &App) -> bool {
        self.shown(cx).is_some_and(|work| !work.is_done())
    }

    pub fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The end closes the form of the step, so what the user wrote goes first.
        self.keep_now(cx);
        again::take_back(&self.work, cx);
        cx.command(Command::EndWork { work: self.work.clone() });
        let back = go::Then::send(Command::PauseWork { work: self.work.clone(), on: false });
        go::tell("Work ended", Some(("Undo", back)), window, cx);
    }

    pub fn tabs(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(work) = self.shown(cx) else { return SubjectTabs::new("work-tabs", 0).into_any_element() };
        let size = self.code.as_ref().map(|code| code.changes.read(cx).size()).unwrap_or_default();
        let at = self.at(cx).and_then(|at| work.steps.iter().position(|step| step.key == at.key));
        let keys: Vec<String> = work.steps.iter().map(|step| step.key.clone()).collect();
        let tabs: Vec<_> = work.steps.iter().map(|step| say::tab(work, step, size, cx)).collect();
        let (is_done, is_tight) = (work.is_done(), work.steps.len() > 6);
        let pick = cx.listener(move |this, index: &usize, window, cx| {
            let step = index.checked_sub(1).and_then(|index| keys.get(index)).cloned();
            this.pick(step.map_or(Tab::Ticket, Tab::Step), window, cx);
        });
        let add = (!is_done).then(|| self.add_button(cx));
        SubjectTabs::new("work-tabs", at.map_or(0, |at| at + 1))
            .tab(
                SubjectTab::new(Icon::Ticket, "Ticket")
                    .started(true)
                    .short(asked(&self.id, cx).unwrap_or_else(|| "Read".into())),
            )
            .tabs(tabs)
            .tight(is_tight)
            .on_pick(move |index, window, cx| pick(&index, window, cx))
            .children(add)
            .into_any_element()
    }

    /// The choice between one part and all the steps, then who does the step.
    fn bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let work = self.shown(cx)?;
        let step = self.at(cx);
        let this = cx.weak_entity();
        let first = step.map_or_else(|| "Ticket".into(), |step| say::name(&step.model.name));
        let parts =
            Segmented::new("step-part", usize::from(self.whole)).slim().option(first).option("All steps").on_pick(
                move |index, window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.whole = index == 1;
                        this.refresh(window, cx);
                    });
                },
            );
        let by = step.filter(|_| !self.whole).map(|step| {
            let profile = crew::doer(&step.model, Some(&work.workspace), cx);
            let works = step.state == StepState::Running && !work.is_done() && !say::is_held(work, step, cx);
            let face = crew::face(&profile).awake(works).size(18.);
            step_by(face, profile.name, go::go(Target::Profile(profile.id.clone())), cx)
        });
        Some(part_bar(cx).child(parts).children(by).into_any_element())
    }

    fn conversation(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let thread = AnyView::from(self.thread.clone()).cached(StyleRefinement::default().size_full());
        work_column(self.bar(cx), thread)
    }

    fn aside(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let full = || StyleRefinement::default().size_full();
        let view = match self.beside {
            Beside::Panel => self.panel.clone().map(AnyView::from),
            Beside::Agents => self.team.clone().map(AnyView::from),
            Beside::Questions => self.questions.clone().map(AnyView::from),
            Beside::Result => None,
        };
        match view {
            Some(view) => view.cached(full()).into_any_element(),
            None => self.result(window, cx),
        }
    }

    /// The main button of the message box, while the message is empty. The other text boxes and what opens beside the
    /// conversation keep the key.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "enter" || !event.keystroke.modifiers.secondary(cx) {
            return;
        }
        let composer = self.thread.read(cx).composer.clone();
        let on_message = composer.focus_handle(cx).is_focused(window);
        let on_page = self.beside == Beside::Result && !window.has_focused_input(cx);
        if (on_message || on_page) && composer.read(cx).is_empty(cx) && self.accept(window, cx) {
            cx.stop_propagation();
        }
    }
}

impl Focusable for StepsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.thread.focus_handle(cx)
    }
}

impl Render for StepsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.steps").entered();
        let conversation = self.conversation(cx);
        let page = match self.on_ticket() {
            true => work_left(self.split).child(conversation),
            false => {
                let aside = self.aside(window, cx);
                let split = WorkSplit::new(self.split, conversation, aside);
                let this = cx.weak_entity();
                let split = split.on_move(move |share, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.split = share;
                        cx.notify();
                    });
                });
                work_page(split)
            }
        };
        page.track_focus(&self.focus).capture_key_down(cx.listener(Self::key_down))
    }
}
