//! What Claude launches in a thread: its subagents, its commands in the background and its plan.

use crate::{Step, StepBody, Timestamp, ToolState, ToolStep, ToolVerb, TurnId, replica::OpenThread};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The plan, the launches that work now with the launches under them, and the others by turn.
#[derive(Debug, Default, PartialEq)]
pub struct Launches {
    pub plan: Vec<PlanItem>,
    pub running: Vec<Launch>,
    /// The newest turn first.
    pub ended: Vec<TurnLaunches>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub call: String,
    /// The type of a subagent, as `Explore`. `None` for a command.
    pub agent: Option<String>,
    pub name: String,
    pub state: ToolState,
    pub background: bool,
    /// The number of launches above it in its list.
    pub depth: usize,
    /// The steps of a subagent.
    pub steps: usize,
    /// The last call of a subagent.
    pub now: Option<(ToolVerb, String)>,
    /// Why it failed, in the words of Claude Code.
    pub failure: Option<String>,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TurnLaunches {
    pub turn: TurnId,
    pub index: u32,
    /// The message of the user that started the turn.
    pub text: String,
    pub launches: Vec<Launch>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanItem {
    pub text: String,
    pub state: PlanState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanState {
    Todo,
    Doing,
    Done,
}

impl Launches {
    pub fn is_empty(&self) -> bool {
        self.plan.is_empty() && self.running.is_empty() && self.ended.is_empty()
    }

    /// The launches that work now, at any depth.
    pub fn working(&self) -> usize {
        self.running.iter().filter(|launch| launch.state == ToolState::Running).count()
    }
}

impl ToolStep {
    /// A subagent, or a call that goes on in the background. `SendMessage` only writes to a subagent.
    pub fn launches(&self) -> bool {
        (self.verb == ToolVerb::Agent && self.name != "SendMessage") || self.background
    }
}

/// A launch in the order of the steps, with the turn of its step.
struct Found<'a> {
    turn: &'a TurnId,
    step: &'a Step,
    tool: &'a ToolStep,
}

/// All the launches of a thread, and what their steps say about them.
struct Index<'a> {
    found: Vec<Found<'a>>,
    calls: HashSet<&'a str>,
    /// The steps of each subagent.
    counts: HashMap<&'a str, usize>,
    /// The last call of each subagent.
    last: HashMap<&'a str, &'a ToolStep>,
}

impl<'a> Index<'a> {
    fn new(steps: &[(&'a TurnId, &'a Step)]) -> Self {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut last: HashMap<&str, &ToolStep> = HashMap::new();
        for (_, step) in steps {
            if let Some(parent) = step.parent() {
                *counts.entry(parent).or_default() += 1;
                if let StepBody::Tool(tool) = &step.body {
                    last.insert(parent, tool);
                }
            }
        }
        let found: Vec<Found> = steps
            .iter()
            .filter_map(|&(turn, step)| match &step.body {
                StepBody::Tool(tool) if tool.launches() => Some(Found { turn, step, tool }),
                _ => None,
            })
            .collect();
        let calls = found.iter().map(|f| f.tool.call.as_str()).collect();
        Self { found, calls, counts, last }
    }

    /// The launch that made this one.
    fn parent(&self, tool: &'a ToolStep) -> Option<&'a str> {
        tool.parent.as_deref().filter(|call| self.calls.contains(call))
    }

    fn get(&self, call: &str) -> Option<&Found<'a>> {
        self.found.iter().find(|f| f.tool.call == call)
    }

    fn working(&self, call: &str) -> bool {
        self.get(call).is_some_and(|f| f.tool.state == ToolState::Running)
    }

    fn under(&self, call: &str) -> impl DoubleEndedIterator<Item = &Found<'a>> {
        self.found.iter().filter(move |f| self.parent(f.tool) == Some(call))
    }

    fn launch(&self, f: &Found, depth: usize) -> Launch {
        let call = f.tool.call.as_str();
        let failure = match (&f.tool.output, f.tool.state) {
            (Some(output), ToolState::Failed) => output.head.lines().next().map(str::to_owned),
            _ => None,
        };
        Launch {
            call: call.to_owned(),
            agent: (f.tool.verb == ToolVerb::Agent).then(|| text(&f.tool.input, "subagent_type")),
            name: f.tool.target.clone(),
            state: f.tool.state,
            background: f.tool.background,
            depth,
            steps: self.counts.get(call).copied().unwrap_or(0),
            now: self.last.get(call).map(|tool| (tool.verb, tool.target.clone())),
            failure: failure.filter(|line| !line.is_empty()),
            started_at: f.step.at,
            ended_at: f.tool.ended_at,
        }
    }

    /// The number of launches above this one that are also in `inside`.
    fn depth_in(&self, f: &Found<'a>, inside: &HashSet<&str>) -> usize {
        let mut depth = 0;
        let mut at = f.tool;
        while let Some(above) = self.parent(at).filter(|call| inside.contains(call)).and_then(|call| self.get(call)) {
            depth += 1;
            at = above.tool;
        }
        depth
    }
}

impl OpenThread {
    pub fn launches(&self) -> Launches {
        let steps: Vec<(&TurnId, &Step)> =
            self.turns.values().flat_map(|turn| self.steps_of(&turn.id).map(move |step| (&turn.id, step))).collect();
        let index = Index::new(&steps);

        let mut running = Vec::new();
        let mut shown: HashSet<&str> = HashSet::new();
        let roots = index.found.iter().filter(|f| {
            f.tool.state == ToolState::Running && !index.parent(f.tool).is_some_and(|call| index.working(call))
        });
        for root in roots {
            let mut stack = vec![(root, 0)];
            while let Some((at, depth)) = stack.pop() {
                if !shown.insert(at.tool.call.as_str()) {
                    continue;
                }
                running.push(index.launch(at, depth));
                stack.extend(index.under(&at.tool.call).rev().map(|f| (f, depth + 1)));
            }
        }

        let mut ended: Vec<TurnLaunches> = Vec::new();
        for turn in self.turns.values().rev() {
            let group: Vec<&Found> =
                index.found.iter().filter(|f| f.turn == &turn.id && !shown.contains(f.tool.call.as_str())).collect();
            if group.is_empty() {
                continue;
            }
            let inside: HashSet<&str> = group.iter().map(|f| f.tool.call.as_str()).collect();
            let launches = group.iter().map(|f| index.launch(f, index.depth_in(f, &inside))).collect();
            ended.push(TurnLaunches { turn: turn.id.clone(), index: turn.index, text: turn.text.clone(), launches });
        }

        Launches { plan: plan(steps.iter().map(|(_, step)| *step)), running, ended }
    }

    /// The plan alone, without the walk through the launches.
    pub fn plan(&self) -> Vec<PlanItem> {
        plan(self.turns.values().flat_map(|turn| self.steps_of(&turn.id)))
    }
}

fn text(input: &Value, key: &str) -> String {
    input.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// The plan of the main conversation. `TodoWrite` gives the whole list, the task tools change it one item at a time.
fn plan<'a>(steps: impl Iterator<Item = &'a Step>) -> Vec<PlanItem> {
    let state = |status: &str| match status {
        "in_progress" => PlanState::Doing,
        "completed" => PlanState::Done,
        _ => PlanState::Todo,
    };
    let mut items: Vec<(String, PlanItem)> = Vec::new();
    for step in steps {
        let StepBody::Tool(tool) = &step.body else { continue };
        if tool.parent.is_some() {
            continue;
        }
        let input = &tool.input;
        match tool.name.as_str() {
            "TodoWrite" => {
                let todos = input["todos"].as_array().into_iter().flatten().enumerate();
                items = todos
                    .map(|(at, todo)| {
                        let item = PlanItem {
                            text: text(todo, "content"),
                            state: state(todo["status"].as_str().unwrap_or("")),
                        };
                        (at.to_string(), item)
                    })
                    .collect();
            }
            "TaskCreate" => {
                let said = tool.output.as_ref().map(|output| output.head.as_str()).unwrap_or_default();
                let id = number_after_hash(said).unwrap_or_else(|| (items.len() + 1).to_string());
                items.push((id, PlanItem { text: text(input, "subject"), state: PlanState::Todo }));
            }
            "TaskUpdate" => {
                let id = input["taskId"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| input["taskId"].as_u64().map(|n| n.to_string()));
                let Some(at) = id.and_then(|id| items.iter().position(|(key, _)| *key == id)) else { continue };
                match input["status"].as_str() {
                    Some("deleted") => drop(items.remove(at)),
                    Some(status) => items[at].1.state = state(status),
                    None => {}
                }
                if let Some(subject) = input["subject"].as_str() {
                    items[at].1.text = subject.to_owned();
                }
            }
            _ => {}
        }
    }
    items.into_iter().map(|(_, item)| item).filter(|item| !item.text.is_empty()).collect()
}

/// `7` in `Task #7 created successfully`.
fn number_after_hash(text: &str) -> Option<String> {
    let rest = &text[text.find('#')? + 1..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Blob, fixtures};
    use serde_json::json;

    struct Build {
        open: OpenThread,
        next: u32,
    }

    impl Build {
        fn new(turns: &[&str]) -> Self {
            let thread = fixtures::thread("a");
            let mut open = OpenThread::default();
            for (index, text) in turns.iter().enumerate() {
                let turn = fixtures::turn(&format!("t{index}"), &thread, index as u32);
                open.turns.insert(index as u32, crate::Turn { text: (*text).to_owned(), ..turn });
            }
            Self { open, next: 0 }
        }

        fn add(&mut self, turn: u32, tool: ToolStep) -> &mut Self {
            let id = TurnId::from(format!("t{turn}").as_str());
            let index = self.next;
            self.next += 1;
            let step = Step {
                id: format!("s{index}").as_str().into(),
                thread: "a".into(),
                turn: id.clone(),
                index,
                at: Timestamp::default(),
                body: StepBody::Tool(tool),
            };
            self.open.steps.entry(id).or_default().insert(index, step);
            self
        }
    }

    fn tool(call: &str, name: &str, parent: Option<&str>, state: ToolState) -> ToolStep {
        let verb = if name == "Agent" { ToolVerb::Agent } else { ToolVerb::Run };
        ToolStep {
            call: call.into(),
            name: name.into(),
            verb,
            target: call.into(),
            input: json!({"subagent_type": "Explore"}),
            output: None,
            state,
            ended_at: None,
            parent: parent.map(str::to_owned),
            cause: None,
            background: false,
            stopped: false,
        }
    }

    fn names(launches: &[Launch]) -> Vec<(String, usize)> {
        launches.iter().map(|launch| (launch.name.clone(), launch.depth)).collect()
    }

    #[test]
    fn a_subagent_that_works_shows_with_all_the_launches_under_it() {
        let mut build = Build::new(&["Find why", "Fix it"]);
        build
            .add(0, tool("old", "Agent", None, ToolState::Done))
            .add(1, tool("promise", "Agent", None, ToolState::Running))
            .add(1, tool("schema", "Agent", Some("promise"), ToolState::Running))
            .add(1, tool("read", "Read", Some("schema"), ToolState::Running))
            .add(1, tool("calls", "Agent", Some("promise"), ToolState::Done))
            .add(1, ToolStep { background: true, ..tool("npm test", "Bash", None, ToolState::Running) })
            .add(1, tool("ls", "Bash", None, ToolState::Done));
        let launches = build.open.launches();
        let running = names(&launches.running);
        assert_eq!(running, [("promise".into(), 0), ("schema".into(), 1), ("calls".into(), 1), ("npm test".into(), 0)]);
        assert_eq!(launches.working(), 3);
        assert_eq!(launches.running[1].now, Some((ToolVerb::Run, "read".into())));
        assert_eq!(launches.running[1].agent.as_deref(), Some("Explore"));
        assert_eq!(launches.running[3].agent, None);
        assert_eq!(launches.ended.len(), 1, "a turn without an ended launch has no group");
        assert_eq!(
            (launches.ended[0].text.as_str(), names(&launches.ended[0].launches)),
            ("Find why", vec![("old".into(), 0)])
        );
    }

    #[test]
    fn a_subagent_that_ended_keeps_its_depth_in_its_turn() {
        let mut build = Build::new(&["Why"]);
        let failed = ToolStep {
            output: Some(Blob::inline("The MCP gitea does not answer\nmore")),
            ..tool("ci", "Agent", Some("top"), ToolState::Failed)
        };
        build
            .add(0, tool("top", "Agent", None, ToolState::Done))
            .add(0, failed)
            .add(0, tool("say", "SendMessage", None, ToolState::Done));
        let launches = build.open.launches();
        assert!(launches.running.is_empty());
        assert_eq!(names(&launches.ended[0].launches), [("top".into(), 0), ("ci".into(), 1)]);
        assert_eq!(launches.ended[0].launches[0].steps, 1);
        assert_eq!(launches.ended[0].launches[1].failure.as_deref(), Some("The MCP gitea does not answer"));
    }

    #[test]
    fn the_plan_is_the_last_list_or_the_tasks_one_by_one() {
        let mut build = Build::new(&["Plan"]);
        let todo =
            |todos: Value| ToolStep { input: json!({"todos": todos}), ..tool("w", "TodoWrite", None, ToolState::Done) };
        build.add(0, todo(json!([{"content": "Old", "status": "pending"}])));
        build.add(
            0,
            todo(json!([{"content": "Read", "status": "completed"}, {"content": "Fix", "status": "in_progress"}])),
        );
        let states: Vec<_> = build.open.launches().plan.into_iter().map(|item| (item.text, item.state)).collect();
        assert_eq!(states, [("Read".into(), PlanState::Done), ("Fix".into(), PlanState::Doing)]);

        let mut build = Build::new(&["Plan"]);
        let create = |subject: &str, said: &str| ToolStep {
            input: json!({"subject": subject}),
            output: Some(Blob::inline(said)),
            ..tool("c", "TaskCreate", None, ToolState::Done)
        };
        let update = |input: Value| ToolStep { input, ..tool("u", "TaskUpdate", None, ToolState::Done) };
        build
            .add(0, create("Read", "Task #1 created successfully: Read"))
            .add(0, create("Fix", "Task #2 created successfully: Fix"))
            .add(0, create("Drop", "Task #3 created successfully: Drop"))
            .add(0, update(json!({"taskId": "1", "status": "completed"})))
            .add(0, update(json!({"taskId": "2", "status": "in_progress", "subject": "Fix the page"})))
            .add(0, update(json!({"taskId": "3", "status": "deleted"})));
        let states: Vec<_> = build.open.launches().plan.into_iter().map(|item| (item.text, item.state)).collect();
        assert_eq!(states, [("Read".into(), PlanState::Done), ("Fix the page".into(), PlanState::Doing)]);
    }
}
