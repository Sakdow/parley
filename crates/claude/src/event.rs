use protocol::{ClaudeModel, ContextFill, Limits, MemoryStop, Server, ToolState, ToolVerb, Usage};
use serde_json::Value;
use std::time::Duration;

/// What the session tells. `parent` is the call of the subagent that made the step.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The process answers. It comes before the first turn.
    Started {
        version: String,
        commands: Vec<Command>,
        models: Vec<ClaudeModel>,
    },
    /// What the session can use. It comes with the first turn, then each time it changes.
    Ready(Box<Ready>),
    /// The identifiers of the messages that start the turn. Empty if Claude starts alone after a background task.
    TurnStart {
        messages: Vec<String>,
    },
    /// A message of the user that came from claude.ai or the Claude app, through Remote Control.
    Prompted {
        id: String,
        text: String,
    },
    /// The link of Remote Control changed. `state` is `connected`, `failed` or `policy_disabled`, in the words of
    /// Claude Code.
    Bridge {
        state: String,
        detail: Option<String>,
    },
    /// The progress of a message that `send` gave.
    Message {
        id: String,
        state: MessageState,
    },
    /// Live text. It goes after the text of the deltas before it.
    TextDelta {
        text: String,
        parent: Option<String>,
    },
    /// A finished block. It replaces the live text.
    Text {
        text: String,
        parent: Option<String>,
    },
    ThinkingStart {
        parent: Option<String>,
    },
    Thinking {
        text: String,
        parent: Option<String>,
    },
    /// Claude writes the input of a call. `ToolStart` gives the input.
    ToolDraft {
        call: String,
        name: String,
        parent: Option<String>,
    },
    ToolStart(Box<ToolStart>),
    ToolEnd(ToolEnd),
    /// The call started a subagent or a command in the background. `task` is its name for Claude Code.
    Task {
        call: String,
        task: String,
    },
    /// The call goes on in the background after its result. `TaskEnd` ends it.
    Backgrounded {
        call: String,
    },
    /// A call that went on in the background ends. `summary` is the last word of Claude Code on it.
    TaskEnd {
        call: String,
        state: ToolState,
        summary: String,
    },
    Permission(Box<Permission>),
    /// Claude no longer waits for the answer.
    PermissionGone {
        id: String,
    },
    /// Claude Code waits for the hooks of this event, such as `Stop`, with no tool at work. `None`: the last one ended.
    Hook {
        event: Option<String>,
    },
    TurnEnd(Box<TurnEnd>),
    /// The two windows of the plan. `Session::limits` gives the rest.
    Limits(Limits),
    ContextFill(ContextFill),
    /// All the tasks that run in the background. Empty when the last one ends.
    Background {
        tasks: Vec<BackgroundTask>,
    },
    /// Something the user may want to know, such as a retry after an error of the API.
    Notice {
        kind: String,
        text: String,
    },
    /// A message this crate does not know.
    Unknown {
        kind: String,
        json: Value,
    },
    /// The last event.
    Exited(Exited),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ready {
    pub session: String,
    pub model: String,
    pub version: String,
    /// The permission mode, in the words of Claude Code.
    pub mode: String,
    pub tools: Vec<String>,
    /// `calls` is always 0 and `on` is always true. The engine knows them.
    pub servers: Vec<Server>,
    pub skills: Vec<String>,
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    pub text: String,
    /// What the user can write after the name.
    pub hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageState {
    Queued,
    /// A turn reads it. This is the running turn if the message came between two tools: `after` is then the last message
    /// of Claude before it. `None` also when Claude said nothing since the message that it read before.
    Taken {
        after: Option<String>,
    },
    Done,
    /// The stop removed it, or stopped the turn that read it.
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolStart {
    pub call: String,
    pub name: String,
    pub verb: ToolVerb,
    pub target: String,
    pub input: Value,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolEnd {
    pub call: String,
    pub output: String,
    /// The bytes of the images of the output.
    pub images: Vec<Vec<u8>>,
    pub state: ToolState,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Permission {
    /// What `answer_permission` takes.
    pub id: String,
    pub call: String,
    pub tool: String,
    pub verb: ToolVerb,
    pub target: String,
    pub input: Value,
    /// The rule that "always" writes. `None` if this call does not allow one.
    pub rule: Option<Value>,
    /// Why Claude Code asks, if it says so.
    pub reason: Option<String>,
    /// The answer is more than yes or no, as for a question of Claude. See [`crate::questions`].
    pub interactive: bool,
    pub parent: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TurnEnd {
    /// The main conversation only, without its subagents.
    pub usage: Usage,
    pub error: Option<String>,
    pub interrupted: bool,
    pub duration: Duration,
    /// All the messages this turn read.
    pub messages: Vec<String>,
    /// No message started the turn.
    pub alone: bool,
    /// The last message of Claude in the main conversation. A new process can resume the conversation there.
    pub reply: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTask {
    pub id: String,
    /// `local_agent` or `local_bash`, in the words of Claude Code.
    pub kind: String,
    pub text: String,
    pub call: Option<String>,
}

impl BackgroundTask {
    pub fn is_agent(&self) -> bool {
        self.kind == "local_agent"
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Exited {
    /// `None` if a signal ended the process.
    pub code: Option<i32>,
    /// The last lines of the error output.
    pub stderr: String,
    /// Why the process did not start, in the words of Claude Code. `resume_target_not_found` is one.
    pub cause: Option<String>,
    /// The process ended because its group, or the computer, had no memory left.
    pub memory: Option<MemoryStop>,
}
