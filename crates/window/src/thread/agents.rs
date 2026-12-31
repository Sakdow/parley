//! The subagents that Claude starts. In the normal mode, the agents of a turn share one line. In the other modes,
//! each one has its line. A click shows them in the panel. Their questions to the user wait above the message box.

use super::{ThreadView, work};
use crate::{
    agents::{Row, name_in, row},
    client::Ask,
    go::{self, Target},
    team, words,
};
use protocol::*;
use ui::prelude::*;

impl ThreadView {
    /// The line of one subagent, or of a message to it, in the detailed modes. It opens the agent in the panel.
    pub(super) fn agent_line(&mut self, step: &Step, tool: &ToolStep, cx: &mut Context<Self>) -> AnyElement {
        let team = cx.replica().open.get(&self.id).map(team::of).unwrap_or_default();
        let is_told = |agent: &&team::Agent| agent.sent.iter().any(|sent| sent.tool.call == tool.call);
        let agent = team.iter().find(|agent| agent.call() == tool.agent()).or_else(|| team.iter().find(is_told));
        let call = agent.map_or(tool.agent(), team::Agent::call).to_string();
        let end = match tool.state {
            _ if !tool.launches() => String::new(),
            _ if tool.stopped => "stopped".to_string(),
            ToolState::Failed | ToolState::Refused => "failed".to_string(),
            ToolState::Done | ToolState::Running => {
                words::count(agent.map_or(0, |agent| agent.tools_of(&tool.call)), "step")
            }
        };
        let row = work::tool_row(step, tool, None, cx);
        let row = if end.is_empty() { row } else { row.end(end) };
        row.end(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)))
            .on_click(go::go(Target::Agent(call)))
            .into_any_element()
    }

    /// The subagents of a turn on one line: how many, what they do, their faces. It opens the team in the panel.
    pub(super) fn team_row(&mut self, turn: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = cx.replica().open.get(&self.id) else { return gpui_kit::Empty.into_any_element() };
        let agents: Vec<_> = team::of(open).into_iter().filter_map(|agent| agent.in_turn(turn)).collect();
        let Some(thread) = cx.replica().threads.get(&self.id) else { return gpui_kit::Empty.into_any_element() };
        let rows: Vec<_> = agents.iter().map(|agent| row(agent, 1, thread, cx)).collect();
        let who = match rows.as_slice() {
            [one] if one.is_known() => one.name.clone(),
            all => words::count(all.len(), "agent"),
        };
        let text = match agents.as_slice() {
            [one] if one.asks > 0 => format!("{}, asks you", one.name()),
            [one] => format!("{}, {}", one.name(), one.state().word().to_lowercase()),
            all => team::tally(all),
        };
        let running = agents.iter().any(|agent| agent.state() == AgentState::Working);
        // The panel shows the agent that works. The line of an older turn opens one of its own.
        let is_last = open.last_turn().is_some_and(|last| last.index == turn);
        let target = match agents.last().filter(|_| !is_last) {
            Some(agent) => Target::Agent(agent.call().into()),
            None => Target::Team,
        };
        TeamRow::new(("team", turn as usize), who, text)
            .faces(rows.iter().map(Row::face))
            .running(running)
            .on_click(go::go(target))
            .into_any_element()
    }

    /// The oldest question of the team that waits for the user. Its button answers it in the panel.
    pub(super) fn team_question(&self, cx: &App) -> Option<AnyElement> {
        let open = cx.replica().open.get(&self.id)?;
        let team = team::of(open);
        let question = *team::asking(open, &team).first()?;
        let name = name_in(&question.from, open, self.thread(cx)?, cx);
        let key = SharedString::from(format!("team-ask-{}", question.id));
        let reply = Button::new("team-reply", "Reply").small().on_click(go::go(Target::Answer(question.id.clone())));
        let banner = Banner::new(key, format!("{name} asks you")).detail(question.text.clone()).stacked();
        Some(banner.child(reply).into_any_element())
    }

    /// What the chip under the message says about the subagents that work now.
    pub(super) fn agents_now(&self, cx: &App) -> Option<String> {
        let open = cx.replica().open.get(&self.id)?;
        let steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
        let is_at_work = |tool: &ToolStep| {
            tool.verb == ToolVerb::Agent && tool.launches() && tool.state == ToolState::Running && !tool.stopped
        };
        let count = steps.filter(|step| matches!(&step.body, StepBody::Tool(tool) if is_at_work(tool))).count();
        (count > 0).then(|| words::count(count, "agent"))
    }
}
