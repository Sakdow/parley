//! The tools of a team. The subagents of a thread, and the main conversation, write posts. The reply of each team
//! tool gives the caller the posts for it that it did not get yet.

use super::{
    AppTool,
    schema::{text, tool},
};
use crate::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Say {
    pub text: String,
    /// `you`, `claude`, `team` or the name of an agent.
    #[serde(default)]
    pub to: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AnswerInput {
    /// The id of the question.
    pub question: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ReadTeam {}

pub(super) fn list() -> Vec<Value> {
    let to = |default: &str| text(&format!("you, claude, team, or the name of an agent. Default: {default}."));
    let say = |name: &str, description: &str, default: &str| {
        let properties = json!({ "text": text("Short. One fact or one question."), "to": to(default) });
        tool(name, description, &["text"], properties)
    };
    vec![
        tool(
            "report",
            "Says where you are, in one line. The user sees it on your line in the team. Call it when a step of your work ends.",
            &["text"],
            json!({ "text": text("One line: what you found or what you do now.") }),
        ),
        say(
            "share",
            "Gives a fact to the team, such as a cause or a number. The other agents get it in their next reply.",
            "team",
        ),
        say(
            "ask",
            "Asks a question and goes on. Ask only what stops you. Work on the rest, then call `read_team` for the answer.",
            "you",
        ),
        tool(
            "answer",
            "Answers a question of another agent.",
            &["question", "text"],
            json!({ "question": text("The id of the question, such as post_12."), "text": text("The answer.") }),
        ),
        tool(
            "hand_off",
            "Gives a task to another agent, or back to claude.",
            &["to", "text"],
            json!({ "to": text("claude or the name of an agent."), "text": text("The task, with what it needs.") }),
        ),
        tool(
            "read_team",
            "Gives the posts for you that you did not get yet. Each team tool gives them too: call it only to wait for an answer.",
            &[],
            json!({}),
        ),
        tool(
            "finish",
            "Says what you found, at the end of the work of a subagent. Claude and the user read it. Claude calls `report_turn`.",
            &["text"],
            json!({ "text": text("What you found or did, in two lines at most.") }),
        ),
    ]
}

type Written = (PostKind, String, Option<Member>, Option<PostId>);

impl Draft<'_> {
    /// Writes the post of a team tool, then gives the caller its new posts. `caller` is the id of the tool call, which
    /// says which subagent calls.
    pub(super) fn team_tool(
        &mut self,
        thread: &Thread,
        caller: Option<&str>,
        tool: AppTool,
    ) -> Result<String, Refusal> {
        let from = self.member_of(caller);
        let mut said = String::new();
        if let Some((kind, text, to, answers)) = self.written(thread, tool)? {
            if text.trim().is_empty() {
                return Err(Refusal::new(RefusalCode::Invalid, "the text is empty"));
            }
            // The user reads the conversation, and looks at the team only to see what the agents do.
            if (&from, kind, &to) == (&Member::Claude, PostKind::Fact, &Some(Member::You)) {
                let detail = "the user reads the conversation, so write this text there as your answer";
                return Err(Refusal::new(RefusalCode::Invalid, detail));
            }
            let id: PostId = self.id();
            said = "Posted.".into();
            let author = match &from {
                Member::Agent(call) => self.run_of(call).map(|(_, tool)| agent_name(tool)).unwrap_or_default(),
                Member::You | Member::Claude => "",
            };
            let (author, thread, from, at, read_by) =
                (author.to_string(), thread.id.clone(), from.clone(), self.now, Vec::new());
            self.put(Change::Post(Post { id, thread, from, author, to, kind, text, answers, at, read_by }));
        }
        Ok(format!("{said}\n\n{}", self.inbox(thread, &from)).trim().to_string())
    }

    /// A post of the user. An agent that works reads it in the reply of its next team tool. Claude gets the others
    /// at once as a message, because it reads no team tool while it waits for its agents or after its turn.
    pub(crate) fn post(
        &mut self,
        thread: &ThreadId,
        to: Option<Member>,
        text: String,
        answers: Option<PostId>,
    ) -> Result<(), Refusal> {
        let thread = self.thread(thread)?.id;
        if text.trim().is_empty() {
            return Err(Refusal::new(RefusalCode::Invalid, "the text is empty"));
        }
        let missing = || Refusal::new(RefusalCode::NotFound, "this question does not exist");
        let question = answers.as_ref().map(|id| self.state.posts.get(id).ok_or_else(missing));
        let to = match question.transpose()? {
            Some(question) => Some(question.from.clone()),
            None => to,
        };
        let kind = if answers.is_some() { PostKind::Answer } else { PostKind::Fact };
        let agent_reads = matches!(&to, Some(Member::Agent(call)) if self.works(call));
        let read_by = if agent_reads { Vec::new() } else { vec![None] };
        let (id, at, from, author): (PostId, _, _, _) = (self.id(), self.now, Member::You, String::new());
        let post = Post { id: id.clone(), thread, from, author, to, kind, text: text.clone(), answers, at, read_by };
        let thread = post.thread.clone();
        self.put(Change::Post(post));
        if agent_reads {
            return Ok(());
        }
        let (thread, turn) = (self.thread(&thread)?, self.id());
        self.start_turn(thread, turn, Origin::Post { post: id }, text, Vec::new(), SendWhen::Now)
    }

    /// A subagent finished. The posts of the user that it did not read go to Claude.
    pub(crate) fn pass_posts(&mut self, thread: &ThreadId, call: &str) -> Result<(), Refusal> {
        let agent = Member::Agent(call.into());
        let is_unread = |post: &&Post| {
            &post.thread == thread
                && post.from == Member::You
                && post.to.as_ref() == Some(&agent)
                && post.is_new_for(&agent)
        };
        let mut unread: Vec<Post> = self.state.posts.values().filter(is_unread).cloned().collect();
        unread.sort_by_key(|post| post.at);
        for mut post in unread {
            post.read_by.push(None);
            let (thread, turn) = (self.thread(thread)?, self.id());
            let (origin, text) = (Origin::Post { post: post.id.clone() }, post.text.clone());
            self.put(Change::Post(post));
            self.start_turn(thread, turn, origin, text, Vec::new(), SendWhen::Now)?;
        }
        Ok(())
    }

    /// Whether the subagent of this call works and reads its posts.
    pub(crate) fn works(&self, call: &str) -> bool {
        self.run_of(call).is_some_and(|(_, tool)| is_at_work(tool))
    }

    /// The call that runs a subagent now: its start, or a message that runs it again.
    fn run_of(&self, agent: &str) -> Option<(&Step, &ToolStep)> {
        self.state.calls.values().find_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.agent() == agent && tool.launches() => Some((step, tool)),
            _ => None,
        })
    }

    fn written(&self, thread: &Thread, tool: AppTool) -> Result<Option<Written>, Refusal> {
        let invalid = |detail: &str| Refusal::new(RefusalCode::Invalid, detail);
        Ok(match tool {
            AppTool::Report(input) => Some((PostKind::Report, input.text, None, None)),
            AppTool::Share(input) => {
                Some((PostKind::Fact, input.text, self.member(thread, input.to.as_deref(), None)?, None))
            }
            AppTool::Ask(input) => {
                let to = self.member(thread, input.to.as_deref(), Some(Member::You))?;
                Some((PostKind::Question, input.text, to, None))
            }
            AppTool::HandOff(input) => {
                let to =
                    self.member(thread, input.to.as_deref(), None)?.ok_or_else(|| invalid("say who gets the task"))?;
                Some((PostKind::Task, input.text, Some(to), None))
            }
            AppTool::Answer(input) => {
                let id = PostId::from(input.question.trim());
                let question = self.state.posts.get(&id).filter(|question| question.thread == thread.id);
                let question = question.ok_or_else(|| invalid("this question does not exist"))?;
                Some((PostKind::Answer, input.text, Some(question.from.clone()), Some(id)))
            }
            AppTool::Finish(input) => Some((PostKind::Done, input.text, Some(Member::Claude), None)),
            _ => None,
        })
    }

    /// The subagent that made the tool call, or the main conversation.
    pub(super) fn member_of(&self, caller: Option<&str>) -> Member {
        let parent = self.call_of(|_, tool| Some(tool.call.as_str()) == caller).and_then(|tool| tool.parent.clone());
        parent.map_or(Member::Claude, Member::Agent)
    }

    /// The member that a name gives. A name finds an agent among those that work now.
    fn member(&self, thread: &Thread, name: Option<&str>, default: Option<Member>) -> Result<Option<Member>, Refusal> {
        let name = name.map(str::trim).unwrap_or_default();
        Ok(match name.to_lowercase().as_str() {
            "" => default,
            "team" | "all" => None,
            "you" | "user" => Some(Member::You),
            "claude" | "main" => Some(Member::Claude),
            _ => {
                let agent = self.call_of(|step, tool| {
                    step.thread == thread.id && is_at_work(tool) && agent_name(tool).eq_ignore_ascii_case(name)
                });
                let agent = agent.ok_or_else(|| {
                    Refusal::new(RefusalCode::Invalid, format!("no agent named {name} works now. Use team or claude."))
                })?;
                Some(Member::Agent(agent.agent().to_owned()))
            }
        })
    }

    /// A tool call that runs now.
    fn call_of(&self, found: impl Fn(&Step, &ToolStep) -> bool) -> Option<&ToolStep> {
        self.state.calls.values().find_map(|step| match &step.body {
            StepBody::Tool(tool) if found(step, tool) => Some(tool),
            _ => None,
        })
    }

    /// The start of the team of `member`. What agents told the whole team before that is about other work: in a work, a
    /// reviewer does not get what the writer said.
    fn team_since(&self, thread: &Thread, member: &Member) -> Timestamp {
        let work = thread.work.as_ref().and_then(|work| self.work(work).ok());
        let step = |turn: &TurnId| work.as_ref()?.step_of(turn)?.started_at;
        let Member::Agent(call) = member else {
            return self.running_turn(&thread.id).and_then(|turn| step(&turn.id)).unwrap_or_default();
        };
        let Some((started, _)) = self.run_of(call) else { return Timestamp::default() };
        let turn = || self.turn(&started.turn).map(|turn| turn.started_at);
        step(&started.turn).or_else(|| turn().ok()).unwrap_or(started.at)
    }

    /// The posts for `member` that it did not get yet. They count as read once a reply gives them.
    fn inbox(&mut self, thread: &Thread, member: &Member) -> String {
        let Some(reader) = member.reader().map(|reader| reader.map(str::to_string)) else { return String::new() };
        let since = self.team_since(thread, member);
        let is_of_now = |post: &&Post| post.to.is_some() || post.from == Member::You || post.at >= since;
        let posts = self.state.posts.values().filter(|post| post.thread == thread.id && post.is_new_for(member));
        let new: Vec<Post> = posts.filter(is_of_now).cloned().collect();
        if new.is_empty() {
            return "No new posts.".into();
        }
        let lines: Vec<String> = new.iter().map(|post| format!("- {}", self.line(post))).collect();
        for mut post in new {
            post.read_by.push(reader.clone());
            self.put(Change::Post(post));
        }
        format!("New posts for you:\n{}", lines.join("\n"))
    }

    /// Keeps on each thread the questions of its agents that wait for the user, after a change that can add or end one.
    pub(crate) fn settle_questions(&mut self) {
        let changed = self.out.changes.iter().filter_map(|change| match change {
            Change::Post(post) if post.kind != PostKind::Report => Some(&post.thread),
            Change::Step(Step { thread, body: StepBody::Tool(tool), .. }) if !is_at_work(tool) => Some(thread),
            _ => None,
        });
        let changed: BTreeSet<ThreadId> = changed.cloned().collect();
        for thread in changed {
            let Ok(thread) = self.thread(&thread) else { continue };
            let asks = self.questions_of(&thread.id);
            if thread.asks != asks {
                self.put(Change::Thread(Thread { asks, ..thread }));
            }
        }
    }

    fn questions_of(&self, thread: &ThreadId) -> Vec<Post> {
        let changed = |call: &str| {
            self.out.changes.iter().rev().find_map(|change| match change {
                Change::Step(Step { body: StepBody::Tool(tool), .. }) if tool.agent() == call && tool.launches() => {
                    Some(is_at_work(tool))
                }
                _ => None,
            })
        };
        let new = self.out.changes.iter().filter_map(|change| match change {
            Change::Post(post) => Some(post),
            _ => None,
        });
        questions(thread, self.state.posts.values().chain(new), |call| changed(call).unwrap_or(self.works(call)))
    }

    /// `question post_12 from Bench: Which size?`. Only a question shows its id: `answer` needs it, and an agent
    /// copies the other ids into its posts, where the user sees them.
    fn line(&self, post: &Post) -> String {
        let kind = match post.kind {
            PostKind::Report => "report",
            PostKind::Fact => "fact",
            PostKind::Question => "question",
            PostKind::Answer => "answer",
            PostKind::Task => "task",
            PostKind::Done => "result",
        };
        let from = match &post.from {
            Member::You => "the user",
            Member::Claude => "claude",
            Member::Agent(_) if !post.author.is_empty() => &post.author,
            Member::Agent(_) => "an agent",
        };
        let question = post.answers.as_ref().and_then(|id| self.state.posts.get(id));
        match (post.kind, question) {
            (PostKind::Question, _) => format!("{kind} {} from {from}: {}", post.id, post.text),
            (_, Some(question)) => format!("{kind} from {from} to \"{}\": {}", question.text, post.text),
            _ => format!("{kind} from {from}: {}", post.text),
        }
    }
}

/// A subagent that the user did not stop. It reads its posts.
fn is_at_work(tool: &ToolStep) -> bool {
    tool.verb == ToolVerb::Agent && tool.launches() && tool.state == ToolState::Running && !tool.stopped
}

/// The questions to the user without an answer, the oldest first. An agent that ended reads no answer, so its question
/// waits for nobody. A later version of a post replaces the one before it.
fn questions<'a>(thread: &ThreadId, posts: impl Iterator<Item = &'a Post>, works: impl Fn(&str) -> bool) -> Vec<Post> {
    let last: BTreeMap<&PostId, &Post> =
        posts.filter(|post| &post.thread == thread).map(|post| (&post.id, post)).collect();
    let all: Vec<&Post> = last.into_values().collect();
    let waits = |post: &&&Post| matches!(&post.from, Member::Agent(call) if works(call)) && post.asks_you(&all);
    let mut asks: Vec<Post> = all.iter().filter(waits).map(|post| (*post).clone()).collect();
    asks.sort_by_key(|post| post.at);
    asks
}

impl State {
    /// The questions of the agents of a thread that wait for the user.
    pub fn questions_of(&self, thread: &ThreadId) -> Vec<Post> {
        let works = |call: &str| {
            self.calls
                .values()
                .any(|step| matches!(&step.body, StepBody::Tool(tool) if tool.agent() == call && is_at_work(tool)))
        };
        questions(thread, self.posts.values(), works)
    }
}

/// The name of an agent: the first line of its description.
fn agent_name(tool: &ToolStep) -> &str {
    tool.target.lines().next().unwrap_or_default().trim()
}
