//! The agents in the card of the swarm: the agents of the last turn, then the earlier ones. An agent opens in place
//! on what it said last.

use super::{TeamPanel, View};
use crate::{
    go::{self, Target},
    team::{self, Agent, first_line},
    words,
};
use protocol::{Member, PlanItem, PlanState, PostKind, StepBody, Timestamp, replica::OpenThread};
use ui::prelude::*;

/// The lines of an open agent. The newest say the most.
const LAST_LINES: usize = 4;

impl TeamPanel {
    pub(super) fn agent_rows(
        &self,
        card: SwarmCard,
        open: &OpenThread,
        agents: &[Agent],
        tasks: &[PlanItem],
        cx: &Context<Self>,
    ) -> SwarmCard {
        let last = agents.last().map(|agent| agent.turn);
        let (now, earlier): (Vec<&Agent>, Vec<&Agent>) = agents.iter().partition(|agent| Some(agent.turn) == last);
        let card = now.into_iter().fold(card, |card, agent| card.row(self.agent_row(agent, open, agents, tasks, cx)));
        if earlier.is_empty() {
            return card;
        }
        let card = card.label(format!("Earlier, {}", words::count(earlier.len(), "agent")));
        earlier.into_iter().fold(card, |card, agent| card.row(self.agent_row(agent, open, agents, tasks, cx)))
    }

    fn agent_row(
        &self,
        agent: &Agent,
        open: &OpenThread,
        agents: &[Agent],
        tasks: &[PlanItem],
        cx: &Context<Self>,
    ) -> AgentRow {
        let own: Vec<&PlanItem> = tasks.iter().filter(|task| task.by.as_deref() == Some(agent.call())).collect();
        let done = own.iter().filter(|task| task.state == PlanState::Done).count();
        let is_open = self.opened.as_deref() == Some(agent.call());
        let opened = is_open.then(|| self.opened_agent(agent, open, agents, cx));
        let call = agent.call().to_string();
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.opened = if this.opened.as_ref() == Some(&call) { None } else { Some(call.clone()) };
            cx.notify();
        });
        AgentRow::new(SharedString::from(format!("agent-{}", agent.call())), agent.name(), agent.state())
            .kind(agent.kind().map(str::to_string))
            .headline(agent.headline())
            .asks(agent.asks > 0)
            .progress(Some((done, own.len())))
            .meta(words::count(agent.tools(), "step"))
            .time(agent.time())
            .opened(opened)
            .on_click(toggle)
    }

    /// What the agent said last, with the buttons that open it, answer it or write to it.
    fn opened_agent(&self, agent: &Agent, open: &OpenThread, agents: &[Agent], cx: &Context<Self>) -> Div {
        let start = agent.head.at;
        let stamp = |at: Timestamp| SharedString::from(words::elapsed(at.since(start)));
        let posted = agent.posts.iter().filter(|post| matches!(post.kind, PostKind::Report | PostKind::Fact));
        let mut lines: Vec<(Timestamp, String)> = posted.map(|post| (post.at, first_line(&post.text))).collect();
        if lines.is_empty() {
            lines = agent
                .steps
                .iter()
                .filter_map(|step| match &step.body {
                    StepBody::Say { text, .. } => Some((step.at, first_line(text))),
                    _ => None,
                })
                .collect();
        }
        let skip = lines.len().saturating_sub(LAST_LINES);
        let lines = lines.into_iter().skip(skip).map(|(at, text)| (stamp(at), SharedString::from(text)));
        let (call, name) = (agent.call().to_string(), agent.name());
        let page = Button::new(SharedString::from(format!("agent-open-{call}")), format!("Open {name}"))
            .small()
            .quiet()
            .on_click(go::go(Target::Agent(call.clone())));
        let write = Button::new(SharedString::from(format!("agent-write-{call}")), format!("Write to {name}"))
            .small()
            .quiet()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.write_to(Some(Member::Agent(call.clone())), window, cx);
            }));
        let question =
            team::asking(open, agents).into_iter().find(|post| post.from == Member::Agent(agent.call().into()));
        let reply = question.map(|question| {
            let id = question.id.clone();
            Button::new(SharedString::from(format!("agent-reply-{}", agent.call())), "Reply")
                .small()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.answer(id.clone(), window, cx)))
                .into_any_element()
        });
        let actions = reply.into_iter().chain([page.into_any_element(), write.into_any_element()]);
        agent_timeline(lines, actions, cx)
    }

    /// Opens the posts on the box, which writes to `to`.
    pub(super) fn write_to(&mut self, to: Option<Member>, window: &mut Window, cx: &mut Context<Self>) {
        self.to = to;
        self.answering = None;
        self.view = View::Posts;
        let field = self.field(window, cx);
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }
}
