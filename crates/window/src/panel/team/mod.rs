//! The subagents of the thread. The team lists them, the newest turn first, then their posts. One agent shows its
//! task, its steps, what it found and its posts.

mod posts;

use super::PanelView;
use crate::{
    client::{Ask as _, News},
    go::{self, Target},
    team::{self, Agent},
    thread::work,
    words,
};
use gpui_kit::component::input::InputState;
use protocol::{
    Command, PostId, StepBody, ThreadId,
    replica::{OpenThread, Touch},
};
use ui::prelude::*;

/// The last steps of an agent say the most. The others wait behind a button.
const LAST_STEPS: usize = 40;
/// The height of a line of the task, which is a message of Claude.
const TASK_LINE: f32 = 22.;

pub struct TeamPanel {
    thread: ThreadId,
    /// The agent on the screen, by the call that starts it. `None` shows the team.
    agent: Option<String>,
    whole_task: bool,
    all_steps: bool,
    filter: posts::Filter,
    /// The question of an agent that the box answers.
    answering: Option<PostId>,
    field: Option<Entity<InputState>>,
    field_events: Option<Subscription>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The number of posts when the user posts. The page goes down once the post arrives.
    follow: Option<usize>,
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
                filter: posts::Filter::default(),
                answering: None,
                field: None,
                field_events: None,
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                follow: None,
                _news: news,
            }
        })
    }

    /// Shows one agent, or the team with `None`.
    pub fn show(&mut self, agent: Option<String>, cx: &mut Context<Self>) {
        if self.agent != agent {
            self.agent = agent;
            self.whole_task = false;
            self.all_steps = false;
            cx.notify();
        }
    }

    fn roster(&self, open: &OpenThread, agents: Vec<Agent>, cx: &Context<Self>) -> AnyElement {
        let Some(last) = agents.last().map(|agent| agent.turn) else {
            return Empty::new(Icon::Team, "No agents yet", "When Claude starts subagents, they show here.")
                .into_any_element();
        };
        let posts = self.posts(open, &agents, cx);
        let (agents, earlier): (Vec<Agent>, Vec<Agent>) = agents.into_iter().partition(|agent| agent.turn == last);
        let now = lens_section(format!("This turn, {}", team::tally(&agents)), cx).child(rows(&agents));
        let before = (!earlier.is_empty()).then(|| {
            let head = format!("Earlier, {}", words::count(earlier.len(), "agent"));
            lens_section(head, cx).child(rows(&earlier))
        });
        lens_sections().child(now).children(before).children(posts).into_any_element()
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

    /// Its texts and its tools, in order. A tool on a file opens the file.
    fn steps(&self, agent: &Agent, cx: &Context<Self>) -> Option<Div> {
        let hidden = if self.all_steps { 0 } else { agent.steps.len().saturating_sub(LAST_STEPS) };
        let lines = agent.steps.iter().skip(hidden).filter_map(|step| match &step.body {
            StepBody::Tool(tool) => {
                let place = work::place_of(&self.thread, &tool.target, cx).filter(|_| work::is_file(tool));
                let row = work::tool_row(step, tool, place.as_ref(), cx);
                let row = match place {
                    Some((repo, path)) => row.on_click(go::go(Target::File { repo, path, line: None })),
                    None => row,
                };
                Some(row.into_any_element())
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

fn rows(agents: &[Agent]) -> Div {
    let rows = agents.iter().map(|agent| {
        AgentRow::new(SharedString::from(format!("agent-{}", agent.call())), agent.name(), agent.state())
            .kind(agent.kind().map(str::to_string))
            .headline(agent.headline())
            .meta(agent.meta())
            .on_click(go::go(Target::Agent(agent.call().to_string())))
    });
    plain_rows(rows)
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
                lens_page("team", &self.focus, self.roster(open, agents, cx)).into_any_element()
            }
            None => {
                if self.follow.is_some_and(|count| open.posts.len() > count) {
                    self.follow = None;
                    self.scroll.scroll_to_bottom();
                }
                let post_box = self.post_box(&field, open, &agents, cx);
                let roster = self.roster(open, team::of(open), cx);
                lens_page_with("team", (&self.focus, &self.scroll), roster, post_box, cx).into_any_element()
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
