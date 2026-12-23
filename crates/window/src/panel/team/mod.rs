//! The swarm of a thread: the subagents that Claude starts. One card shows the agents, their tasks or their posts,
//! and an agent opens in place. The page of one agent shows its task, its steps, what it found and its posts.

mod agents;
mod posts;
mod send;
mod tasks;

use super::PanelView;
use crate::{
    client::{Ask as _, News},
    go,
    team::{self, Agent},
    thread::{result::ResultView, work},
    words,
};
use gpui_kit::component::input::InputState;
use protocol::{
    Command, Member, PostId, StepBody, StepId, ThreadId,
    replica::{OpenThread, Touch},
};
use std::collections::HashMap;
use ui::prelude::*;

/// The last steps of an agent say the most. The others wait behind a button.
const LAST_STEPS: usize = 40;
/// The height of a line of the task, which is a message of Claude.
const TASK_LINE: f32 = 22.;

/// What the card of the swarm shows.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum View {
    #[default]
    Agents,
    Tasks,
    Posts,
}

const VIEWS: [View; 3] = [View::Agents, View::Tasks, View::Posts];

pub struct TeamPanel {
    thread: ThreadId,
    /// The agent on the screen, by the call that starts it. `None` shows the swarm.
    agent: Option<String>,
    whole_task: bool,
    all_steps: bool,
    /// What the tools of this agent gave back, for the lines that the user opened.
    results: HashMap<StepId, Entity<ResultView>>,
    view: View,
    /// The agent open in the card, by its call.
    opened: Option<String>,
    filter: posts::Filter,
    /// The question of an agent that the box answers.
    answering: Option<PostId>,
    /// The member that the box writes to. `None` writes to all.
    to: Option<Member>,
    /// The list of the members is open above the box.
    choosing: bool,
    field: Option<Entity<InputState>>,
    field_events: Option<Subscription>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _news: Subscription,
}

impl TeamPanel {
    pub fn new(thread: ThreadId, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let own = thread.clone();
            let news = cx.subscribe(&client, move |_, _, news: &News, cx| match news {
                News::Loaded => cx.notify(),
                News::Touch(Touch::Thread(thread)) if *thread == own => cx.notify(),
                _ => {}
            });
            Self {
                thread,
                agent: None,
                whole_task: false,
                all_steps: false,
                results: HashMap::new(),
                view: View::default(),
                opened: None,
                filter: posts::Filter::default(),
                answering: None,
                to: None,
                choosing: false,
                field: None,
                field_events: None,
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                _news: news,
            }
        })
    }

    /// Shows one agent, or the swarm with `None`.
    pub fn show(&mut self, agent: Option<String>, cx: &mut Context<Self>) {
        if self.agent != agent {
            self.agent = agent;
            self.whole_task = false;
            self.all_steps = false;
            self.results.clear();
            cx.notify();
        }
    }

    fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        cx.notify();
    }

    /// The card of the swarm, on the view that the user picked.
    fn card(&self, open: &OpenThread, agents: &[Agent], cx: &Context<Self>) -> AnyElement {
        if agents.is_empty() {
            return Empty::new(Icon::Team, "No agents yet", "When Claude starts subagents, they show here.")
                .into_any_element();
        }
        let tasks = open.tasks();
        let posts = team::posts(open).len();
        let picked = VIEWS.iter().position(|view| *view == self.view).unwrap_or_default();
        let this = cx.entity().downgrade();
        let pick = move |index: usize, _: &mut Window, cx: &mut App| {
            let view = VIEWS.get(index).copied().unwrap_or_default();
            let _ = this.update(cx, |this, cx| this.set_view(view, cx));
        };
        let switch = Segmented::new("swarm-view", picked)
            .option("Agents")
            .counted("Tasks", tasks.len())
            .counted("Posts", posts)
            .on_pick(pick);
        let working = agents.iter().any(|agent| agent.state() == AgentState::Working);
        let card = SwarmCard::new(words::count(agents.len(), "agent"), team::tally(agents)).working(working);
        let card = card.switch(switch);
        match self.view {
            View::Agents => self.agent_rows(card, open, agents, &tasks, cx),
            View::Tasks => tasks::groups(card, &tasks, agents),
            View::Posts => self.posts(card, open, agents, cx),
        }
        .into_any_element()
    }

    fn agent_page(&self, agent: &Agent, open: &OpenThread, team: &[Agent], cx: &Context<Self>) -> AnyElement {
        let kind = agent.kind().map(|kind| format!(", {kind}")).unwrap_or_default();
        let meta = format!("{}, {}{kind}", agent.state().word(), agent.meta());
        // A result of one line is already the title.
        let more = agent.result().filter(|result| result.trim().lines().nth(1).is_some());
        let result =
            more.map(|result| lens_section("Result", cx).child(markdown("agent-result", result.to_string(), cx)));
        lens_sections()
            .child(AgentTitle::new(agent.name(), agent.headline(), meta))
            .child(self.task(agent, cx))
            .children(self.steps(agent, cx))
            .children(result)
            .children(self.posts_of(agent, open, team, cx))
            .into_any_element()
    }

    fn task(&self, agent: &Agent, cx: &Context<Self>) -> Div {
        let task = agent.task().to_string();
        let lines = cx.replica().settings.output_lines as usize;
        let long = shown_lines(&task) > lines;
        let whole = self.whole_task;
        let label = if whole { "Collapse" } else { "Full task" };
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.whole_task = !this.whole_task;
            cx.notify();
        });
        let fold = (long && !whole).then_some(lines as f32 * TASK_LINE);
        let toggle = long.then(|| Button::new("agent-task-whole", label).small().quiet().on_click(toggle));
        lens_section("Task", cx).child(quote(markdown("agent-task", task, cx), fold, cx)).children(toggle)
    }

    /// Opens what a tool gave back, or closes it.
    fn toggle_result(&mut self, id: &StepId, cx: &mut Context<Self>) {
        cx.notify();
        if self.results.remove(id).is_some() {
            return;
        }
        let open = cx.replica().open.get(&self.thread);
        let step =
            open.and_then(|open| open.steps.values().flat_map(|steps| steps.values()).find(|step| step.id == *id));
        let Some(StepBody::Tool(tool)) = step.map(|step| &step.body) else { return };
        let Some(result) = tool.output.as_ref().map(|output| ResultView::new(id.clone(), output)) else { return };
        let view = cx.new(|cx| {
            let mut result = result;
            result.open(cx);
            result
        });
        self.results.insert(id.clone(), view);
    }

    /// Its texts and its tools, in order. A tool on a file opens the file, and another one shows what it gave back.
    fn steps(&self, agent: &Agent, cx: &Context<Self>) -> Option<Div> {
        let hidden = if self.all_steps { 0 } else { agent.steps.len().saturating_sub(LAST_STEPS) };
        let lines = agent.steps.iter().skip(hidden).filter_map(|step| match &step.body {
            StepBody::Tool(tool) => {
                let place = work::place_of(&self.thread, &tool.target, cx).filter(|_| work::is_file(tool));
                let row = work::tool_row(step, tool, place.as_ref(), cx);
                let id = step.id.clone();
                let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_result(&id, cx));
                let row = match place {
                    Some(place) => row.on_click(go::go(work::target_of(tool, place))),
                    None if tool.output.as_ref().is_some_and(|output| !output.is_empty()) => row.on_click(toggle),
                    None => row,
                };
                let result = self.results.get(&step.id).map(|view| view.clone().into_any_element());
                Some(plain_rows([Some(row.into_any_element()), result].into_iter().flatten()).into_any_element())
            }
            StepBody::Say { text, .. } => {
                let text = markdown(("agent-said", step.index as usize), text.clone(), cx);
                Some(agent_text(text, cx).into_any_element())
            }
            StepBody::Think { .. } | StepBody::Raw { .. } => None,
        });
        let lines: Vec<AnyElement> = lines.collect();
        let more = (hidden > 0).then(|| {
            let all = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.all_steps = true;
                cx.notify();
            });
            Button::new("agent-all-steps", format!("Show {hidden} earlier")).small().quiet().on_click(all)
        });
        (!lines.is_empty()).then(|| lens_section("Steps", cx).children(more).child(plain_rows(lines)))
    }
}

impl PanelView for TeamPanel {
    /// "Stop all" while an agent works. Claude goes on with its turn.
    fn actions(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let replica = cx.replica();
        let Some(open) = replica.open.get(&self.thread) else { return Vec::new() };
        if self.agent.is_some() || !team::of(open).iter().any(|agent| agent.state() == AgentState::Working) {
            return Vec::new();
        }
        let thread = self.thread.clone();
        let stop = Button::new("stop-agents", "Stop all")
            .quiet()
            .before(Icon::Stop)
            .on_click(move |_, _, cx| cx.command(Command::StopAgents { thread: thread.clone() }));
        vec![stop.into_any_element()]
    }
}

/// While the user answers a question, the keyboard goes to the box.
impl Focusable for TeamPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match (&self.answering, &self.field) {
            (Some(_), Some(field)) => field.focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

impl Render for TeamPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = self.field(window, cx);
        let replica = cx.replica();
        let Some(open) = replica.open.get(&self.thread) else {
            return lens_page("team", &self.focus, gpui_kit::Empty).into_any_element();
        };
        let agents = team::of(open);
        match &self.agent {
            None if agents.is_empty() => {
                lens_page("team", &self.focus, self.card(open, &agents, cx)).into_any_element()
            }
            None => {
                let post_box = self.post_box(&field, open, &agents, cx);
                let card = self.card(open, &agents, cx);
                lens_page_with("team", (&self.focus, &self.scroll), card, post_box, cx).into_any_element()
            }
            Some(call) => {
                let content = match agents.iter().find(|agent| agent.call() == call) {
                    Some(agent) => self.agent_page(agent, open, &agents, cx),
                    None => Empty::new(Icon::Team, "No such agent", "Its thread does not have it anymore.")
                        .into_any_element(),
                };
                lens_page("team", &self.focus, content).into_any_element()
            }
        }
    }
}
