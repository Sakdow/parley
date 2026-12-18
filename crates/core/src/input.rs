use crate::tools::AppTool;
use protocol::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Clone)]
#[expect(clippy::large_enum_variant, reason = "an input lives only for its decision")]
pub enum Input {
    /// The user asks for something.
    Command(Command),
    /// Something happened: in Claude Code, on the forge, in Git or in the engine.
    Fact(Fact),
}

#[derive(Debug, Clone)]
#[expect(clippy::large_enum_variant, reason = "an input lives only for its decision")]
pub enum Fact {
    EngineStarted,
    Claude {
        thread: ThreadId,
        fact: ClaudeFact,
    },
    Tool {
        thread: ThreadId,
        call: RequestId,
        tool: AppTool,
    },
    WorktreeReady {
        thread: ThreadId,
        cwd: PathBuf,
    },
    CheckpointMade {
        checkpoint: Checkpoint,
    },
    CheckpointPruned {
        checkpoint: CheckpointId,
    },
    /// What Git says about the files that a turn changed.
    Measured {
        turn: TurnId,
        changed: Vec<FileStat>,
    },
    Restored {
        checkpoint: CheckpointId,
        files: u32,
    },
    Summarized {
        thread: ThreadId,
        summary: String,
    },

    RepoOpened {
        workspace: WorkspaceId,
        repo: Repo,
    },
    /// The local clone of a pull request, found on the disk. No workspace holds it.
    CloneFound {
        repo: Repo,
    },
    /// The forge knows more about a pull request than the state.
    PullSeen {
        pull: Pull,
        notice: Option<PullNotice>,
        workspace: Option<WorkspaceId>,
    },
    HoldElapsed {
        pull: PullId,
    },
    MessagesSent {
        pull: PullId,
        sent: Vec<(MessageId, u64)>,
        whole: bool,
    },
    SendFailed {
        pull: PullId,
        messages: Vec<MessageId>,
        reason: String,
    },
    /// The forge deleted the review that had these messages.
    TakenBack {
        pull: PullId,
        remotes: Vec<u64>,
    },
    Shortened {
        message: MessageId,
        text: String,
    },
    /// The pull request has new commits. Each entry says where the line of a message is now.
    AnchorsMoved {
        moves: Vec<(MessageId, Option<Anchor>)>,
    },

    StaleFound {
        workspace: WorkspaceId,
        line: StaleLine,
    },
    Conflicted {
        workspace: WorkspaceId,
        thread: Option<ThreadId>,
        repo: RepoId,
        path: String,
    },
    DeliveryMoved {
        delivery: DeliveryId,
        step: u32,
        state: DeliveryState,
        detail: String,
        failure: Option<DeliveryFailure>,
    },
    TokenStored {
        present: bool,
    },
    /// Sent each minute. It starts the work that waited for a time limit.
    MinutePassed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullNotice {
    Arrived,
}

/// What the stream of a `claude` process says, in the words of the app.
#[derive(Debug, Clone)]
pub enum ClaudeFact {
    Ready(SessionFacts),
    /// The process reads the message of this turn now: at the start of its work, or between two steps.
    Took {
        turn: TurnId,
    },
    /// The process does not read the message of this turn any more.
    Dropped {
        turn: TurnId,
    },
    /// The process starts to work without a message, because a task in the background ended.
    Woke,
    /// `parent` is the call of the subagent that wrote it.
    Text {
        text: String,
        parent: Option<String>,
    },
    Thinking {
        text: String,
        parent: Option<String>,
    },
    ToolStart {
        call: String,
        name: String,
        verb: ToolVerb,
        target: String,
        input: Value,
        parent: Option<String>,
    },
    ToolEnd {
        call: String,
        output: Blob,
        state: ToolState,
    },
    /// The call goes on in the background after its result. `TaskEnd` ends it.
    Backgrounded {
        call: String,
    },
    /// A call that went on in the background ends.
    TaskEnd {
        call: String,
        state: ToolState,
        summary: Blob,
    },
    SkillCause {
        call: String,
        cause: String,
    },
    Permission {
        call: String,
        tool: String,
        verb: ToolVerb,
        target: String,
        input: Value,
        rule: Option<Value>,
    },
    PermissionWithdrawn {
        call: String,
    },
    TurnEnd {
        usage: Usage,
        stopped: bool,
        error: Option<String>,
        /// No message took part in the work.
        alone: bool,
    },
    /// The engine did not send the message of this turn.
    NotSent {
        turn: TurnId,
        refusal: Refusal,
    },
    Fill(ContextFill),
    Unknown {
        kind: String,
        json: Value,
    },
    Exited {
        code: Option<i32>,
        detail: String,
        /// The memory is the reason of the end.
        memory: Option<MemoryStop>,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionFacts {
    pub session: String,
    pub model: Option<String>,
}

/// Work for the engine. Each effect goes to the lane of its thread, of its pull request or of the engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    /// Starts the process if it does not run, then sends the message of the turn.
    Prompt {
        thread: ThreadId,
        turn: TurnId,
    },
    Interrupt {
        thread: ThreadId,
    },
    AnswerPermission {
        thread: ThreadId,
        call: String,
        allow: bool,
        rule: Option<Value>,
        message: Option<String>,
    },
    AnswerTool {
        call: RequestId,
        reply: ToolReply,
    },
    SetMode {
        thread: ThreadId,
        mode: Mode,
    },
    SetModel {
        thread: ThreadId,
        model: Option<String>,
    },
    /// The process starts again before the next message, with another list of servers or folders.
    Reconfigure {
        thread: ThreadId,
    },
    CloseSession {
        thread: ThreadId,
    },
    Worktree {
        thread: ThreadId,
        repo: RepoId,
    },
    Checkpoint {
        thread: ThreadId,
        turn: TurnId,
    },
    Measure {
        thread: ThreadId,
        turn: TurnId,
    },
    Restore {
        checkpoint: CheckpointId,
    },
    Summarize {
        thread: ThreadId,
    },

    OpenRepo {
        workspace: WorkspaceId,
        path: PathBuf,
    },
    PollPulls,
    FindPull {
        url: String,
    },
    FetchPull {
        pull: PullId,
    },
    Hold {
        pull: PullId,
        at: Timestamp,
    },
    SendReview {
        pull: PullId,
        messages: Vec<MessageId>,
        whole: bool,
    },
    TakeBack {
        pull: PullId,
        remote: u64,
    },
    /// The forge never gets it twice: the engine does not run it again after a stop.
    AnswerTalk {
        pull: PullId,
        place: Option<TalkPlace>,
        text: String,
    },
    Shorten {
        message: MessageId,
    },
    StoreToken {
        token: String,
    },

    WriteRule {
        rule: ProposedRule,
        text: String,
    },
    FixStale {
        line: StaleLine,
        text: String,
    },
    Resolve {
        repo: RepoId,
        path: String,
        side: Side,
    },
    Deliver {
        delivery: DeliveryId,
        plan: DeliveryPlan,
    },
    Show {
        thread: ThreadId,
        target: ShowTarget,
    },
    Notify {
        decision: DecisionId,
    },
}

impl Effect {
    /// These effects do not wait behind the work of a lane.
    pub fn is_urgent(&self) -> bool {
        matches!(
            self,
            Self::Interrupt { .. }
                | Self::AnswerPermission { .. }
                | Self::AnswerTool { .. }
                | Self::Show { .. }
                | Self::Notify { .. }
        )
    }

    /// The engine must run these effects again if it stopped before their end. The others are useless
    /// after a new start, or a second run is dangerous.
    pub fn survives_restart(&self) -> bool {
        matches!(self, Self::SendReview { .. } | Self::WriteRule { .. } | Self::FetchPull { .. })
    }
}

/// The answer to an MCP tool call of Claude.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolReply {
    Text(String),
    Error(String),
    /// The engine fills the answer with the content of the review.
    Review(PullId),
}
