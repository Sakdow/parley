//! What each agent of a thread did, minute by minute, and what goes between Claude and the agents that it started.

use crate::{replica::OpenThread, *};
use std::collections::BTreeMap;

const MINUTE: i64 = 60_000;

/// The kind of work of a minute. The one that says the most comes last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Deed {
    Thinks,
    Reads,
    Searches,
    Runs,
    Changes,
    Fails,
}

impl Deed {
    fn of(tool: &ToolStep) -> Self {
        if tool.state == ToolState::Failed && !tool.stopped {
            return Self::Fails;
        }
        match tool.verb {
            ToolVerb::Read | ToolVerb::Fetch | ToolVerb::Skill => Self::Reads,
            ToolVerb::Search => Self::Searches,
            ToolVerb::Edit | ToolVerb::Write => Self::Changes,
            ToolVerb::Run | ToolVerb::Server | ToolVerb::App | ToolVerb::Other => Self::Runs,
            ToolVerb::Agent | ToolVerb::Plan => Self::Thinks,
        }
    }
}

/// A minute where an agent worked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Minute {
    /// Since the start of 1970.
    pub at: i64,
    pub deed: Deed,
    /// The steps of this minute.
    pub steps: u32,
    /// The step that says the most: its verb and its target. `None` for a text or a thought.
    pub tool: Option<(ToolVerb, String)>,
}

impl Minute {
    pub fn starts_at(&self) -> Timestamp {
        Timestamp(self.at * MINUTE)
    }
}

/// Something that goes between Claude and an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub at: i64,
    /// The call that started the agent.
    pub agent: String,
    /// The agent gives its result. If not, Claude gives it a task.
    pub is_result: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Hours {
    /// By the call that started the agent. `None` is Claude. The oldest minute first.
    lanes: BTreeMap<Option<String>, Vec<Minute>>,
    pub passes: Vec<Handoff>,
}

/// What an agent did in a minute: its strongest deed, its steps, and the tool of this deed.
type Found<'a> = (Deed, u32, Option<&'a ToolStep>);

impl Hours {
    /// The work of a thread between two times. The step that runs lasts until `now`.
    pub fn of(open: &OpenThread, since: Timestamp, now: Timestamp) -> Self {
        let mut found: BTreeMap<(Option<&str>, i64), Found> = BTreeMap::new();
        let mut passes = Vec::new();
        let steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
        for step in steps {
            let (deed, tool, until) = match &step.body {
                StepBody::Say { .. } | StepBody::Think { .. } => (Deed::Thinks, None, step.at),
                StepBody::Tool(tool) => {
                    if tool.verb == ToolVerb::Agent && tool.parent.is_none() {
                        passes.extend(passes_of(step, tool));
                    }
                    (Deed::of(tool), Some(tool), end_of(step, tool, now))
                }
                StepBody::Raw { .. } => continue,
            };
            let (first, last) = (step.at.0.max(since.0), until.0.min(now.0));
            for at in first.div_euclid(MINUTE)..=last.div_euclid(MINUTE) {
                let own = found.entry((step.parent(), at)).or_insert((deed, 0, tool));
                own.1 += 1;
                if deed >= own.0 {
                    (own.0, own.2) = (deed, tool);
                }
            }
        }
        let mut lanes: BTreeMap<Option<String>, Vec<Minute>> = BTreeMap::new();
        for ((agent, at), (deed, steps, tool)) in found {
            let tool = tool.map(|tool| (tool.verb, tool.target.clone()));
            lanes.entry(agent.map(String::from)).or_default().push(Minute { at, deed, steps, tool });
        }
        let first = since.0.div_euclid(MINUTE);
        passes.retain(|pass| (first..=now.0.div_euclid(MINUTE)).contains(&pass.at));
        Self { lanes, passes }
    }

    /// The minutes where this agent worked, the oldest first.
    pub fn lane(&self, agent: Option<&str>) -> &[Minute] {
        self.lanes.get(&agent.map(String::from)).map(Vec::as_slice).unwrap_or_default()
    }
}

/// A subagent and a command in the background have their own life: Claude goes on after it starts them.
fn end_of(step: &Step, tool: &ToolStep, now: Timestamp) -> Timestamp {
    match (tool.launches(), tool.state) {
        (true, _) => step.at,
        (_, ToolState::Running) => now,
        _ => tool.ended_at.unwrap_or(step.at),
    }
}

fn passes_of(step: &Step, tool: &ToolStep) -> impl Iterator<Item = Handoff> {
    let pass =
        |at: Timestamp, is_result| Handoff { at: at.0.div_euclid(MINUTE), agent: tool.agent().into(), is_result };
    let is_over = tool.launches() && tool.state == ToolState::Done;
    let result = tool.ended_at.filter(|_| is_over).map(|at| pass(at, true));
    std::iter::once(pass(step.at, false)).chain(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{thread, turn};
    use serde_json::Value;

    fn tool(call: &str, verb: ToolVerb, parent: Option<&str>, ended: Option<i64>) -> ToolStep {
        ToolStep {
            call: call.into(),
            name: "Tool".into(),
            verb,
            target: format!("{call}.ts"),
            input: Value::Null,
            output: None,
            state: if ended.is_some() { ToolState::Done } else { ToolState::Running },
            ended_at: ended.map(|minute| Timestamp(minute * MINUTE)),
            parent: parent.map(String::from),
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }
    }

    fn hours(tools: Vec<(i64, ToolStep)>) -> Hours {
        let turn = turn("t", &thread("th"), 0);
        let steps = tools.into_iter().enumerate().map(|(index, (minute, tool))| {
            let (index, at) = (index as u32, Timestamp(minute * MINUTE + 1_000));
            let id = format!("s{index}").into();
            (index, Step { id, thread: "th".into(), turn: turn.id.clone(), index, at, body: StepBody::Tool(tool) })
        });
        let steps = [(turn.id.clone(), steps.collect())].into();
        let open = OpenThread { turns: [(0, turn)].into(), steps, ..OpenThread::default() };
        Hours::of(&open, Timestamp(10 * MINUTE), Timestamp(20 * MINUTE))
    }

    fn minutes(lane: &[Minute]) -> Vec<(i64, Deed, u32)> {
        lane.iter().map(|minute| (minute.at, minute.deed, minute.steps)).collect()
    }

    #[test]
    fn a_minute_keeps_the_step_that_says_the_most() {
        let hours = hours(vec![
            (11, tool("a", ToolVerb::Read, None, Some(11))),
            (11, tool("b", ToolVerb::Edit, None, Some(11))),
            (11, tool("c", ToolVerb::Search, None, Some(11))),
            (12, ToolStep { state: ToolState::Failed, ..tool("d", ToolVerb::Run, None, Some(12)) }),
        ]);
        assert_eq!(minutes(hours.lane(None)), [(11, Deed::Changes, 3), (12, Deed::Fails, 1)]);
        assert_eq!(hours.lane(None)[0].tool, Some((ToolVerb::Edit, "b.ts".into())));
    }

    #[test]
    fn a_long_command_fills_its_minutes_and_the_one_that_runs_lasts_until_now() {
        let hours = hours(vec![
            (8, tool("old", ToolVerb::Read, None, Some(9))),
            (9, tool("a", ToolVerb::Run, None, Some(12))),
            (19, tool("b", ToolVerb::Run, Some("agent"), None)),
        ]);
        assert_eq!(minutes(hours.lane(None)), [10, 11, 12].map(|at| (at, Deed::Runs, 1)));
        assert_eq!(minutes(hours.lane(Some("agent"))), [19, 20].map(|at| (at, Deed::Runs, 1)));
    }

    #[test]
    fn a_task_goes_to_an_agent_and_its_result_comes_back() {
        let background = ToolStep { background: true, ..tool("two", ToolVerb::Agent, None, None) };
        let hours = hours(vec![(11, tool("one", ToolVerb::Agent, None, Some(15))), (12, background)]);
        let pass = |at, agent: &str, is_result| Handoff { at, agent: agent.into(), is_result };
        assert_eq!(hours.passes, [pass(11, "one", false), pass(15, "one", true), pass(12, "two", false)]);
        assert_eq!(minutes(hours.lane(None)), [(11, Deed::Thinks, 1), (12, Deed::Thinks, 1)]);
    }
}
