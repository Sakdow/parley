//! The subagents that Claude starts. In the normal mode, the agents of a turn share one line. In the other modes,
//! each one has its line. A click shows them in the panel. Their questions to the user wait above the message box.

use super::{ThreadView, work};
use crate::{
    client::Ask,
    go::{self, Target},
    team, words,
};
use protocol::*;
use ui::prelude::*;

impl ThreadView {
    /// The steps of a subagent, in all the turns.
    fn agent_steps(&self, call: &str, cx: &App) -> usize {
        let Some(open) = cx.replica().open.get(&self.id) else { return 0 };
        let steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
        steps.filter(|step| step.parent() == Some(call) && matches!(step.body, StepBody::Tool(_))).count()
    }

    /// The line of one subagent, in the detailed modes. It opens the agent in the panel.
    pub(super) fn agent_line(&mut self, step: &Step, tool: &ToolStep, cx: &mut Context<Self>) -> AnyElement {
        let end = match tool.state {
            ToolState::Done => words::count(self.agent_steps(&tool.call, cx), "step"),
            _ if tool.stopped => "stopped".to_string(),
            ToolState::Failed | ToolState::Refused => "failed".to_string(),
            ToolState::Running => words::count(self.agent_steps(&tool.call, cx), "step"),
        };
        work::tool_row(step, tool, None, cx)
            .end(end)
            .end(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)))
            .on_click(go::go(Target::Agent(tool.call.clone())))
            .into_any_element()
    }

    /// The subagents of a turn on one line: how many, what they do, their faces. It opens the team in the panel.
    pub(super) fn team_row(&mut self, turn: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = cx.replica().open.get(&self.id) else { return gpui_kit::Empty.into_any_element() };
        let mut agents = team::of(open);
        agents.retain(|agent| agent.turn == turn);
        let text = match agents.as_slice() {
            [one] if one.asks > 0 => format!("{}, asks you", one.name()),
            [one] => format!("{}, {}", one.name(), one.state().word().to_lowercase()),
            all => team::tally(all),
        };
        let running = agents.iter().any(|agent| agent.state() == AgentState::Working);
        TeamRow::new(("team", turn as usize), words::count(agents.len(), "agent"), text)
            .names(agents.iter().map(team::Agent::name))
            .running(running)
            .on_click(go::go(Target::Team))
            .into_any_element()
    }

    /// The oldest question of the team that waits for the user. Its button answers it in the panel.
    pub(super) fn team_question(&self, cx: &App) -> Option<AnyElement> {
        let open = cx.replica().open.get(&self.id)?;
        let team = team::of(open);
        let question = *team::asking(open, &team).first()?;
        let name = team::name_of(&question.from, &team);
        let key = SharedString::from(format!("team-ask-{}", question.id));
        let reply = Button::new("team-reply", "Reply").small().on_click(go::go(Target::Answer(question.id.clone())));
        let banner = Banner::new(key, format!("{name} asks you")).detail(question.text.clone()).stacked();
        Some(banner.child(reply).into_any_element())
    }

    /// What the chip under the message says about the subagents that work now.
    pub(super) fn agents_now(&self, cx: &App) -> Option<String> {
        let open = cx.replica().open.get(&self.id)?;
        let steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
        let running = steps.filter(|step| {
            matches!(&step.body, StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.state == ToolState::Running)
        });
        let count = running.count();
        (count > 0).then(|| words::count(count, "subagent"))
    }
}
