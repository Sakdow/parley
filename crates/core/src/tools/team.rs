//! The tools of a team. The subagents of a thread, and the main conversation, write posts. The reply of each team
//! tool gives the caller the posts for it that it did not get yet.

use super::{
    AppTool,
    schema::{text, tool},
};
use crate::*;
use serde::Deserialize;
use serde_json::{Value, json};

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
            let id: PostId = self.id();
            said = "Posted.".into();
            let author = match &from {
                Member::Agent(call) => self.call_of(|_, tool| tool.call == *call).map(agent_name).unwrap_or_default(),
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

    /// Whether the subagent of this call works and reads its posts.
    fn works(&self, call: &str) -> bool {
        self.call_of(|_, tool| tool.call == call && tool.verb == ToolVerb::Agent && !tool.stopped).is_some()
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
                let question = self.state.posts.get(&id).ok_or_else(|| invalid("this question does not exist"))?;
                Some((PostKind::Answer, input.text, Some(question.from.clone()), Some(id)))
            }
            AppTool::Finish(input) => Some((PostKind::Done, input.text, Some(Member::Claude), None)),
            _ => None,
        })
    }

    /// The subagent that made the tool call, or the main conversation.
    fn member_of(&self, caller: Option<&str>) -> Member {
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
                    step.thread == thread.id
                        && tool.verb == ToolVerb::Agent
                        && agent_name(tool).eq_ignore_ascii_case(name)
                });
                let agent = agent.ok_or_else(|| {
                    Refusal::new(RefusalCode::Invalid, format!("no agent named {name} works now. Use team or claude."))
                })?;
                Some(Member::Agent(agent.call.clone()))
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

    /// The posts for `member` that it did not get yet. They count as read once a reply gives them.
    fn inbox(&mut self, thread: &Thread, member: &Member) -> String {
        let Some(reader) = member.reader().map(|reader| reader.map(str::to_string)) else { return String::new() };
        let posts = self.state.posts.values();
        let new: Vec<Post> =
            posts.filter(|post| post.thread == thread.id && post.is_new_for(member)).cloned().collect();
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

/// The name of an agent: the first line of its description.
fn agent_name(tool: &ToolStep) -> &str {
    tool.target.lines().next().unwrap_or_default().trim()
}
