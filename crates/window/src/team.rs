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
    /// What Claude wrote to it since, the oldest first. A message to an agent that ended runs it again.
    pub sent: Vec<Sent<'a>>,
    pub steps: Vec<&'a Step>,
    /// What it wrote to the team, oldest first.
    pub posts: Vec<&'a Post>,
    /// Its questions that wait for the user. An agent that ends asks nothing.
    pub asks: usize,
}

/// A message of Claude to a subagent.
pub struct Sent<'a> {
    pub turn: u32,
    pub head: &'a Step,
    pub tool: &'a ToolStep,
}

/// The subagents of the main conversation, in the order that Claude starts them.
pub fn of(open: &OpenThread) -> Vec<Agent<'_>> {
    let mut team: Vec<Agent> = Vec::new();
    let mut steps = Vec::new();
    for turn in open.turns.values() {
        for step in open.steps_of(&turn.id) {
            match &step.body {
                StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.parent.is_none() => {
                    let reader = team.iter_mut().rfind(|agent| agent.is_told_by(tool));
                    if let Some(agent) = reader {
                        agent.sent.push(Sent { turn: turn.index, head: step, tool });
                        continue;
                    }
                    team.push(Agent {
                        turn: turn.index,
                        head: step,
                        tool,
                        sent: Vec::new(),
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

/// Who else a post of the user goes to: `@Bench big files measure 1k` goes to the agent Bench big files, `@claude` to
/// the main conversation and `@all` to each member. The first word of a name is enough when one agent has it: `@bench
/// measure 1k`. `None` when the text names nobody. `team` has the call and the name of each agent.
pub fn addressee(text: &str, team: &[(&str, &str)]) -> Option<(Option<Member>, String)> {
    let rest = text.trim().strip_prefix('@')?;
    let lower = rest.to_lowercase();
    let named = team.iter().filter(|(_, name)| lower.starts_with(&name.to_lowercase()));
    let whole = named.max_by_key(|(_, name)| name.len());
    let word = lower.split_whitespace().next().unwrap_or_default();
    let first = |name: &str| name.split_whitespace().next().is_some_and(|first| first.to_lowercase() == word);
    let by_word: Vec<_> = team.iter().filter(|(_, name)| first(name)).collect();
    let after = |name: &str| rest.get(name.len()..).unwrap_or(rest).trim().to_string();
    match (whole, by_word.as_slice()) {
        (Some((call, name)), _) => Some((Some(Member::Agent((*call).into())), after(name))),
        (None, [(call, _)]) => Some((Some(Member::Agent((*call).into())), after(word))),
        _ if word == "claude" => Some((Some(Member::Claude), after(word))),
        _ if word == "all" => Some((None, after(word))),
        _ => None,
    }
}

/// Whether Claude started a subagent in the thread.
pub fn has_any(open: &OpenThread) -> bool {
    let mut steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
    steps.any(|step| matches!(&step.body, StepBody::Tool(tool) if tool.verb == ToolVerb::Agent))
}

/// What the agents do, in few words: `1 working, 1 asks you, 1 done`. Each agent counts one time.
pub fn tally(team: &[Agent]) -> String {
    let count = |state: AgentState, asks: bool| {
        team.iter().filter(|agent| agent.state() == state && (agent.asks > 0) == asks).count()
    };
    let part = |state: AgentState| match count(state, false) {
        0 => String::new(),
        n => format!("{n} {}", state.word().to_lowercase()),
    };
    let asks = match count(AgentState::Working, true) {
        0 => String::new(),
        1 => "1 asks you".into(),
        n => format!("{n} ask you"),
    };
    let ended = [AgentState::Failed, AgentState::Stopped, AgentState::Done].map(part);
    words::join([part(AgentState::Working), asks].into_iter().chain(ended))
}

impl<'a> Agent<'a> {
    pub fn call(&self) -> &str {
        &self.tool.call
    }

    /// A message of a thread that does not know the call of its reader has the name of the agent.
    fn is_told_by(&self, tool: &ToolStep) -> bool {
        let same = || tool.resumes.is_none() && tool.target == self.tool.target;
        tool.name == TO_AGENT && (tool.resumes.as_deref() == Some(self.call()) || same())
    }

    /// The call that the agent works for, or worked for: its start, or the last message that ran it again.
    pub fn run(&self) -> &'a ToolStep {
        self.sent.iter().rev().map(|sent| sent.tool).find(|tool| tool.launches()).unwrap_or(self.tool)
    }

    /// The start of each run, the oldest first.
    fn starts(&self) -> impl Iterator<Item = (&'a Step, &'a ToolStep)> {
        let again = self.sent.iter().filter(|sent| sent.tool.launches()).map(|sent| (sent.head, sent.tool));
        std::iter::once((self.head, self.tool)).chain(again)
    }

    pub fn ended_at(&self) -> Option<Timestamp> {
        self.run().ended_at
    }

    /// The last turn in which Claude started it or wrote to it.
    pub fn last_turn(&self) -> u32 {
        self.sent.last().map_or(self.turn, |sent| sent.turn)
    }

    /// The agent at the end of a turn. `None`: Claude did not write to it in this turn.
    pub fn in_turn(mut self, turn: u32) -> Option<Self> {
        if self.turn != turn && self.sent.iter().all(|sent| sent.turn != turn) {
            return None;
        }
        if self.last_turn() > turn {
            self.sent.retain(|sent| sent.turn <= turn);
            self.asks = 0;
        }
        Some(self)
    }

    /// The tools of the run that this call started. Zero for a message that runs nothing.
    pub fn tools_of(&self, call: &str) -> usize {
        let mut starts = self.starts().skip_while(|(_, tool)| tool.call != call).map(|(head, _)| head.at);
        let Some(from) = starts.next() else { return 0 };
        let until = starts.next();
        let is_in = |step: &&&Step| step.at >= from && until.is_none_or(|until| step.at < until);
        self.steps.iter().filter(is_in).filter(|step| matches!(step.body, StepBody::Tool(_))).count()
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
        let run = self.run();
        match (run.state, run.stopped) {
            (ToolState::Done, _) => AgentState::Done,
            (_, true) => AgentState::Stopped,
            (ToolState::Running, false) => AgentState::Working,
            (ToolState::Failed | ToolState::Refused, false) => AgentState::Failed,
        }
    }

    /// What it gives back to the main conversation, once it ends.
    pub fn result(&self) -> Option<&'a str> {
        self.results().last().filter(|(call, _)| *call == self.run().call).map(|(_, (text, _))| text)
    }

    /// What each run gave back, by the call that started the run. A run that works gives nothing.
    pub fn results(&self) -> impl Iterator<Item = (&'a str, (&'a str, Option<Timestamp>))> {
        let starts: Vec<_> = self.starts().collect();
        let until = |index: usize| starts.get(index + 1).map(|(head, _)| head.at);
        let found: Vec<_> = starts
            .iter()
            .enumerate()
            .filter(|(_, (_, tool))| tool.state != ToolState::Running)
            .filter_map(|(index, (head, tool))| {
                let output = || tool.output.as_ref().map(|output| output.head.as_str());
                let text = self.handed(head.at, until(index)).or_else(output)?;
                (!text.trim().is_empty()).then_some((tool.call.as_str(), (text, tool.ended_at)))
            })
            .collect();
        found.into_iter()
    }

    /// The report that the agent gave with a call of its own. The output of the run then only names this call.
    fn handed(&self, from: Timestamp, until: Option<Timestamp>) -> Option<&'a str> {
        let is_in = |at: Timestamp| at >= from && until.is_none_or(|until| at < until);
        self.steps.iter().rev().filter(|step| is_in(step.at)).find_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.name == HANDBACK => tool.input.get("message")?.as_str(),
            _ => None,
        })
    }

    /// What it does now, or what it found. What it posted for the user comes first.
    pub fn headline(&self) -> String {
        let again = self.sent.iter().rev().find(|sent| sent.tool.launches());
        let since = again.map(|sent| sent.head.at).unwrap_or_default();
        let posts = || self.posts.iter().rev().filter(|post| post.at >= since);
        let posted = |kind: PostKind| posts().find(|post| post.kind == kind).map(|post| first_line(&post.text));
        if let Some(done) = posted(PostKind::Done) {
            return done;
        }
        if let Some(result) = self.result() {
            return first_line(result);
        }
        if let Some(report) = posted(PostKind::Report) {
            return report;
        }
        let said = self.steps.iter().rev().filter(|step| step.at >= since).find_map(|step| match &step.body {
            StepBody::Say { text, .. } => Some(first_line(text)),
            _ => None,
        });
        said.unwrap_or_else(|| first_line(again.and_then(|sent| message(sent.tool)).unwrap_or(self.task())))
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.tool.input.get(key).and_then(Value::as_str)
    }
}

/// What Claude wrote to a subagent.
pub fn message(tool: &ToolStep) -> Option<&str> {
    tool.input.get("message").and_then(Value::as_str)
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
            resumes: None,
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
        assert_eq!(team[0].headline(), "Found it in search.ts");
        assert_eq!(team[1].headline(), "I look in the node.");
        assert_eq!(team[1].kind(), Some("Explore"));
        assert_eq!(tally(&team), "1 working, 1 done");
        assert!(has_any(&open));
    }

    #[test]
    fn a_post_names_one_agent_with_an_at() {
        let team = [("a1", "Target of a1"), ("a2", "Target of a2")];
        let to = |to: Member, text: &str| Some((Some(to), text.to_string()));
        assert_eq!(addressee("@target of A2 measure it", &team), to(Member::Agent("a2".into()), "measure it"));
        assert_eq!(addressee("@Claude stop them", &team), to(Member::Claude, "stop them"));
        assert_eq!(addressee("  @all stop ", &team), Some((None, "stop".into())));
        assert_eq!(addressee("@nobody here", &team), None);
        assert_eq!(addressee("@target stop", &team), None, "two agents have this word");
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
        assert_eq!(tally(&team), "1 asks you, 1 done");
    }

    #[test]
    fn an_agent_that_has_not_said_anything_shows_its_task() {
        let team_of = open(vec![tool("a1", ToolVerb::Agent, ToolState::Running, None)]);
        let team = of(&team_of);
        assert_eq!(team[0].headline(), "Find the key.");
    }

    #[test]
    fn an_agent_that_claude_asks_again_stays_one_agent() {
        let at = |body: StepBody, change: &dyn Fn(&mut ToolStep)| match body {
            StepBody::Tool(mut tool) => {
                change(&mut tool);
                StepBody::Tool(tool)
            }
            other => other,
        };
        let sent = |call: &str, state, resumes: Option<&str>, background| {
            at(tool(call, ToolVerb::Agent, state, None), &|tool| {
                tool.name = TO_AGENT.into();
                tool.input = serde_json::json!({ "to": "a1", "message": format!("Look again for {call}.") });
                (tool.resumes, tool.background) = (resumes.map(String::from), background);
                tool.target = "Target of a1".into();
            })
        };
        let report = |call: &str, text: &str| {
            at(tool(call, ToolVerb::Other, ToolState::Done, Some("a1")), &|tool| {
                (tool.name, tool.input) = (HANDBACK.into(), serde_json::json!({ "message": text }));
            })
        };
        let mut open = open(vec![
            tool("a1", ToolVerb::Agent, ToolState::Done, None),
            report("h1", "The first report."),
            sent("s1", ToolState::Done, Some("a1"), true),
            tool("r1", ToolVerb::Read, ToolState::Done, Some("a1")),
            report("h2", "The second report."),
            sent("s2", ToolState::Done, None, false),
            sent("s3", ToolState::Running, Some("a1"), true),
        ]);
        for step in open.steps.values_mut().flat_map(|steps| steps.values_mut()) {
            step.at = Timestamp(i64::from(step.index) * 1_000);
        }
        let team = of(&open);
        assert_eq!(team.len(), 1, "a message of an old thread finds the agent by its name");
        let agent = &team[0];
        assert_eq!((agent.call(), agent.state(), agent.sent.len()), ("a1", AgentState::Working, 3));
        assert_eq!(agent.result(), None);
        assert_eq!(agent.headline(), "Look again for s3.", "the report of an old run is not what it does now");
        let reports: Vec<_> = agent.results().map(|(call, (text, _))| (call, text)).collect();
        assert_eq!(reports, [("a1", "The first report."), ("s1", "The second report.")]);
        assert_eq!((agent.tools_of("a1"), agent.tools_of("s1"), agent.tools_of("s2")), (1, 2, 0));
        assert_eq!(agent.run().call, "s3");
    }
}
