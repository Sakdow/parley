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
    /// Something happened: in the agent program, on the forge, in Git or in the engine.
    Fact(Fact),
}

#[derive(Debug, Clone)]
#[expect(clippy::large_enum_variant, reason = "an input lives only for its decision")]
pub enum Fact {
    EngineStarted,
    Agent {
        thread: ThreadId,
        fact: AgentFact,
    },
    Tool {
        thread: ThreadId,
        call: RequestId,
        /// The id of the tool call in the conversation, when Claude Code gives it.
        caller: Option<String>,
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
        block: Option<RevertedBlock>,
    },
    Summarized {
        thread: ThreadId,
        summary: String,
    },
    /// The conversation goes back to `at`, a message of Claude. `None` starts a new conversation. The turns in
    /// `dropped` go, then `text` leaves as a new message.
    Rewound {
        thread: ThreadId,
        at: Option<String>,
        dropped: Vec<TurnId>,
        text: Option<String>,
    },
    /// The thread `id` continues the conversation of `thread` from `at`, the last message of Claude in its turn `turn`.
    Branched {
        id: ThreadId,
        thread: ThreadId,
        turn: u32,
        at: String,
    },

    RepoOpened {
        workspace: WorkspaceId,
        repo: Repo,
    },
    /// The engine keeps a copy of an image of the user in `file`.
    ImageKept {
        workspace: WorkspaceId,
        slot: ImageSlot,
        file: PathBuf,
    },
    /// Git says new things about a repository that the app knows: its folder, its name, its remote or its first commit.
    RepoRead {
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

/// What the agent program of a thread says, in the words of the app. The `claude` crate reads it in the stream of
/// Claude Code.
#[derive(Debug, Clone)]
pub enum AgentFact {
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
    /// The user wrote this message in claude.ai or the Claude app. Claude Code has it, so its turn waits for `Took`.
    Prompted {
        text: String,
    },
    /// The state of Remote Control.
    Remote(Remote),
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
    /// Claude Code waits for the hooks of `event` with no tool at work. `None`: the last one ended.
    Hook {
        event: Option<String>,
    },
    TurnEnd {
        usage: Usage,
        stopped: bool,
        error: Option<String>,
        /// No message took part in the work.
        alone: bool,
        /// The last message of Claude in the turn.
        reply: Option<String>,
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
    StopAgents {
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
    /// Turns Remote Control on or off. `AgentFact::Remote` tells how it went.
    Remote {
        thread: ThreadId,
        on: bool,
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
    /// `paths` are the two names of a renamed file.
    RevertBlock {
        thread: ThreadId,
        checkpoint: CheckpointId,
        paths: Vec<String>,
        block: RevertedBlock,
    },
    Summarize {
        thread: ThreadId,
    },
    /// Finds in the stored turns where the conversation parts, puts the files back if `files`, and tells
    /// `Fact::Rewound` with `text`.
    Rewind {
        thread: ThreadId,
        turn: TurnId,
        files: bool,
        text: Option<String>,
    },
    /// Finds the last message of Claude in `turn`, and tells `Fact::Branched`.
    Branch {
        id: ThreadId,
        thread: ThreadId,
        turn: TurnId,
    },

    OpenRepo {
        workspace: WorkspaceId,
        path: PathBuf,
    },
    /// Copies an image of the user into the folder of the engine.
    KeepImage {
        workspace: WorkspaceId,
        slot: ImageSlot,
        source: PathBuf,
    },
    /// Deletes the copies of the images that no workspace shows.
    SweepImages,
    MoveRepo {
        repo: RepoId,
        path: PathBuf,
    },
    PollPulls,
    FindPull {
        url: String,
    },
    FetchPull {
        pull: PullId,
    },
    /// Removes the copy where Claude changed and ran the code of a pull request during a pass.
    DropCopy {
        pull: PullId,
    },
    Hold {
        pull: PullId,
        at: Timestamp,
    },
    SendReview {
        pull: PullId,
        messages: Vec<MessageId>,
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
    /// The work that the user asked for in a thread is over.
    NotifyEnd {
        turn: TurnId,
    },
}

impl Effect {
    /// These effects do not wait behind the work of a lane.
    pub fn is_urgent(&self) -> bool {
        matches!(
            self,
            Self::Interrupt { .. }
                | Self::StopAgents { .. }
                | Self::AnswerPermission { .. }
                | Self::AnswerTool { .. }
                | Self::Show { .. }
                | Self::Notify { .. }
                | Self::NotifyEnd { .. }
        )
    }

    /// The engine must run these effects again if it stopped before their end. The others are useless
    /// after a new start, or a second run is dangerous.
    pub fn survives_restart(&self) -> bool {
        matches!(
            self,
            Self::SendReview { .. } | Self::WriteRule { .. } | Self::FetchPull { .. } | Self::DropCopy { .. }
        )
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
