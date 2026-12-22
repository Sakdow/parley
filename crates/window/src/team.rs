//! The subagents that Claude starts in a thread: its team. The thread sums them up on one line, the panel lists them
//! with their posts.

use crate::words;
use protocol::{replica::OpenThread, *};
use serde_json::Value;
use ui::AgentState;

/// A subagent: the call that starts it in the main conversation, and the steps that it makes.
pub struct Agent<'a> {
    pub turn: u32,
    pub head: &'a Step,
    pub tool: &'a ToolStep,
    pub steps: Vec<&'a Step>,
    /// What it wrote to the team, oldest first.
    pub posts: Vec<&'a Post>,
    /// Its questions that wait for the user. An agent that ends asks nothing.
    pub asks: usize,
}

/// The subagents of the main conversation, in the order that Claude starts them.
pub fn of(open: &OpenThread) -> Vec<Agent<'_>> {
    let mut team = Vec::new();
    let mut steps = Vec::new();
    for turn in open.turns.values() {
        for step in open.steps_of(&turn.id) {
            match &step.body {
                StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.parent.is_none() => {
                    team.push(Agent {
                        turn: turn.index,
                        head: step,
                        tool,
                        steps: Vec::new(),
                        posts: Vec::new(),
                        asks: 0,
                    });
                }
                _ if step.parent().is_some() => steps.push(step),
                _ => {}
            }
        }
    }
    for step in steps {
        if let Some(agent) = team.iter_mut().find(|agent| step.parent() == Some(agent.call())) {
            agent.steps.push(step);
        }
    }
    let all = posts(open);
    for post in &all {
        let Member::Agent(call) = &post.from else { continue };
        if let Some(agent) = team.iter_mut().find(|agent| agent.call() == call) {
            agent.posts.push(post);
        }
    }
    for agent in &mut team {
        agent.asks = agent.posts.iter().filter(|post| waits(post, &all, std::slice::from_ref(agent))).count();
    }
    team
}

/// The posts of the thread, oldest first.
pub fn posts(open: &OpenThread) -> Vec<&Post> {
    let mut posts: Vec<&Post> = open.posts.values().collect();
    posts.sort_by_key(|post| post.at);
    posts
}

/// The questions that wait for the user, oldest first.
pub fn asking<'a>(open: &'a OpenThread, team: &[Agent]) -> Vec<&'a Post> {
    let all = posts(open);
    all.iter().copied().filter(|post| waits(post, &all, team)).collect()
}

/// A question to the user that has no answer yet, from a member that still works. An agent that ends can no longer
/// read the answer.
pub fn waits(post: &Post, all: &[&Post], team: &[Agent]) -> bool {
    let works = match &post.from {
        Member::Agent(call) => team.iter().any(|agent| agent.call() == call && agent.state() == AgentState::Working),
        Member::You | Member::Claude => true,
    };
    works && post.asks_you(all)
}

/// `You`, `Claude` or the name of an agent.
pub fn name_of(member: &Member, team: &[Agent]) -> String {
    match member {
        Member::You => "You".into(),
        Member::Claude => "Claude".into(),
        Member::Agent(call) => {
            team.iter().find(|agent| agent.call() == call).map_or_else(|| "Agent".into(), Agent::name)
        }
    }
}

/// Who a post of the user goes to: `@Bench big files measure 1k` goes to the agent Bench big files, a text without
/// a name to all. The first word of a name is enough when one agent has it: `@bench measure 1k`.
pub fn addressee(text: &str, team: &[Agent]) -> (Option<Member>, String) {
    let Some(rest) = text.trim().strip_prefix('@') else { return (None, text.trim().to_string()) };
    let lower = rest.to_lowercase();
    let whole = team
        .iter()
        .map(|agent| (agent, agent.name()))
        .filter(|(_, name)| lower.starts_with(&name.to_lowercase()))
        .max_by_key(|(_, name)| name.len());
    let word = lower.split_whitespace().next().unwrap_or_default();
    let first = |name: &str| name.split_whitespace().next().is_some_and(|first| first.to_lowercase() == word);
    let by_word: Vec<_> = team.iter().filter(|agent| first(&agent.name())).collect();
    let after = |name: &str| rest.get(name.len()..).unwrap_or(rest).trim().to_string();
    match (whole, by_word.as_slice()) {
        (Some((agent, name)), _) => (Some(Member::Agent(agent.call().into())), after(&name)),
        (None, [agent]) => (Some(Member::Agent(agent.call().into())), after(word)),
        _ if word == "claude" => (Some(Member::Claude), after("claude")),
        _ => (None, text.trim().to_string()),
    }
}

/// Whether Claude started a subagent in the thread.
pub fn has_any(open: &OpenThread) -> bool {
    let mut steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
    steps.any(|step| matches!(&step.body, StepBody::Tool(tool) if tool.verb == ToolVerb::Agent))
}

/// What the agents do, in few words: `2 working, 1 asks you, 1 done`.
pub fn tally(team: &[Agent]) -> String {
    let count = |state: AgentState| team.iter().filter(|agent| agent.state() == state).count();
    let part = |state: AgentState| match count(state) {
        0 => String::new(),
        n => format!("{n} {}", state.word().to_lowercase()),
    };
    let asks = match team.iter().map(|agent| agent.asks).sum::<usize>() {
        0 => String::new(),
        n => format!("{n} asks you"),
    };
    let ended = [AgentState::Failed, AgentState::Stopped, AgentState::Done].map(part);
    words::join([part(AgentState::Working), asks].into_iter().chain(ended))
}

impl Agent<'_> {
    pub fn call(&self) -> &str {
        &self.tool.call
    }

    pub fn name(&self) -> String {
        let name = first_line(&self.tool.target);
        if name.is_empty() { "Agent".into() } else { name }
    }

    /// Such as Explore. The kind that Claude Code takes when it names none says nothing.
    pub fn kind(&self) -> Option<&str> {
        self.text("subagent_type").filter(|kind| !kind.is_empty() && *kind != "general-purpose")
    }

    pub fn task(&self) -> &str {
        self.text("prompt").unwrap_or_default()
    }

    /// A stopped agent shows as stopped before Claude Code ends it.
    pub fn state(&self) -> AgentState {
        match (self.tool.state, self.tool.stopped) {
            (ToolState::Done, _) => AgentState::Done,
            (_, true) => AgentState::Stopped,
            (ToolState::Running, false) => AgentState::Working,
            (ToolState::Failed | ToolState::Refused, false) => AgentState::Failed,
        }
    }

    /// The calls of tools. The texts are not steps.
    pub fn tools(&self) -> usize {
        self.steps.iter().filter(|step| matches!(step.body, StepBody::Tool(_))).count()
    }

    /// What it gives back to the main conversation, once it ends.
    pub fn result(&self) -> Option<&str> {
        let output = self.tool.output.as_ref().map(|output| output.head.as_str());
        output.filter(|output| self.state() != AgentState::Working && !output.trim().is_empty())
    }

    /// What it does now, or what it found. What it posted for the user comes first.
    pub fn headline(&self) -> String {
        let posted =
            |kind: PostKind| self.posts.iter().rev().find(|post| post.kind == kind).map(|post| first_line(&post.text));
        if let Some(done) = posted(PostKind::Done) {
            return done;
        }
        if let Some(result) = self.result() {
            return first_line(result);
        }
        if let Some(report) = posted(PostKind::Report) {
            return report;
        }
        let said = self.steps.iter().rev().find_map(|step| match &step.body {
            StepBody::Say { text, .. } => Some(first_line(text)),
            _ => None,
        });
        said.unwrap_or_else(|| first_line(self.task()))
    }

    /// `22 steps, 1m 12s`. The time shows once it ends.
    pub fn meta(&self) -> String {
        let ended = self.tool.ended_at.filter(|_| self.state() != AgentState::Working);
        let spent = ended.map(|ended| words::elapsed(ended.since(self.head.at)));
        words::join([words::count(self.tools(), "step"), spent.unwrap_or_default()])
    }

    /// Since it started: up to its last step while it works, its whole time once it ends.
    pub fn time(&self) -> String {
        let ended = self.tool.ended_at.filter(|_| self.state() != AgentState::Working);
        let end = ended.or_else(|| self.steps.last().map(|step| step.at));
        end.map(|end| words::elapsed(end.since(self.head.at))).unwrap_or_default()
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.tool.input.get(key).and_then(Value::as_str)
    }
}

/// The first line of a text, without the signs of Markdown that a line of plain text would show.
pub fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    line.trim_start_matches('#').trim().replace('`', "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures::{thread, turn};

    fn tool(call: &str, verb: ToolVerb, state: ToolState, parent: Option<&str>) -> StepBody {
        StepBody::Tool(ToolStep {
            call: call.into(),
            name: "Tool".into(),
            verb,
            target: format!("Target of {call}"),
            input: serde_json::json!({ "prompt": "Find the key.\nLook everywhere.", "subagent_type": "Explore" }),
            output: Some(Blob::inline("Found it in search.ts\nLine 12.")),
            state,
            ended_at: Some(Timestamp(72_000)),
            parent: parent.map(String::from),
            cause: None,
            background: false,
            stopped: false,
        })
    }

    fn open(bodies: Vec<StepBody>) -> OpenThread {
        let thread = thread("th_team");
        let turn = turn("tu_team", &thread, 0);
        let mut open = OpenThread::default();
        for (index, body) in bodies.into_iter().enumerate() {
            let id = format!("st_{index}").into();
            let step = Step {
                id,
                thread: thread.id.clone(),
                turn: turn.id.clone(),
                index: index as u32,
                at: Timestamp(0),
                body,
            };
            open.steps.entry(turn.id.clone()).or_default().insert(step.index, step);
        }
        open.turns.insert(turn.index, turn);
        open
    }

    #[test]
    fn each_agent_has_its_steps_and_says_what_it_found_once_it_ends() {
        let open = open(vec![
            tool("a1", ToolVerb::Agent, ToolState::Done, None),
            tool("a2", ToolVerb::Agent, ToolState::Running, None),
            tool("r1", ToolVerb::Read, ToolState::Done, Some("a1")),
            StepBody::Say { text: "I look in the node.".into(), parent: Some("a2".into()) },
            tool("r2", ToolVerb::Read, ToolState::Done, Some("a1")),
        ]);
        let team = of(&open);
        assert_eq!(team.iter().map(Agent::call).collect::<Vec<_>>(), ["a1", "a2"]);
        assert_eq!(team[0].tools(), 2);
        assert_eq!(team[0].headline(), "Found it in search.ts");
        assert_eq!(team[0].meta(), "2 steps, 1m 12s");
        assert_eq!(team[1].headline(), "I look in the node.");
        assert_eq!(team[1].kind(), Some("Explore"));
        assert_eq!(tally(&team), "1 working, 1 done");
        assert!(has_any(&open));
    }

    #[test]
    fn a_post_names_one_agent_with_an_at() {
        let open = open(vec![
            tool("a1", ToolVerb::Agent, ToolState::Running, None),
            tool("a2", ToolVerb::Agent, ToolState::Running, None),
        ]);
        let team = of(&open);
        let to = |call: &str| Some(Member::Agent(call.into()));
        assert_eq!(addressee("@target of A2 measure it", &team), (to("a2"), "measure it".into()));
        assert_eq!(addressee("@Claude stop them", &team), (Some(Member::Claude), "stop them".into()));
        assert_eq!(addressee("  all of you, stop ", &team), (None, "all of you, stop".into()));
        assert_eq!(addressee("@nobody here", &team), (None, "@nobody here".into()));
        assert_eq!(addressee("@target stop", &team), (None, "@target stop".into()), "two agents have this word");
    }

    #[test]
    fn a_stopped_agent_shows_as_stopped_unless_it_finished_first() {
        let stopped = |state| match tool("a", ToolVerb::Agent, state, None) {
            StepBody::Tool(tool) => StepBody::Tool(ToolStep { stopped: true, ..tool }),
            other => other,
        };
        let open = open(vec![
            stopped(ToolState::Running),
            stopped(ToolState::Failed),
            stopped(ToolState::Done),
            tool("b", ToolVerb::Agent, ToolState::Failed, None),
        ]);
        let team = of(&open);
        let states: Vec<_> = team.iter().map(Agent::state).collect();
        let wanted = [AgentState::Stopped, AgentState::Stopped, AgentState::Done, AgentState::Failed];
        assert_eq!(states.len(), 4);
        assert!(wanted.iter().all(|state| states.contains(state)), "{states:?}");
        assert_eq!(tally(&team), "1 failed, 2 stopped, 1 done");
    }

    #[test]
    fn only_an_agent_that_works_asks_the_user() {
        let mut open = open(vec![
            tool("a1", ToolVerb::Agent, ToolState::Running, None),
            tool("a2", ToolVerb::Agent, ToolState::Done, None),
        ]);
        for (id, call) in [("post_1", "a1"), ("post_2", "a2")] {
            let post = Post {
                id: id.into(),
                thread: "th_team".into(),
                from: Member::Agent(call.into()),
                author: String::new(),
                to: Some(Member::You),
                kind: PostKind::Question,
                text: "Count the TODO lines too?".into(),
                answers: None,
                at: Timestamp(0),
                read_by: Vec::new(),
            };
            open.posts.insert(post.id.clone(), post);
        }
        let team = of(&open);
        assert_eq!((team[0].asks, team[1].asks), (1, 0));
        assert_eq!(asking(&open, &team).iter().map(|post| post.id.as_str()).collect::<Vec<_>>(), ["post_1"]);
        assert_eq!(tally(&team), "1 working, 1 asks you, 1 done");
    }

    #[test]
    fn an_agent_that_has_not_said_anything_shows_its_task() {
        let team_of = open(vec![tool("a1", ToolVerb::Agent, ToolState::Running, None)]);
        let team = of(&team_of);
        assert_eq!(team[0].headline(), "Find the key.");
        assert_eq!(team[0].meta(), "0 steps");
    }
}
