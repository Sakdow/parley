use crate::*;
use serde::{Deserialize, Serialize};

/// A new version of one object. The store writes it and the windows receive it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Workspace(Workspace),
    WorkspaceGone(WorkspaceId),
    Repo(Repo),
    RepoGone(RepoId),
    Settings(Box<Settings>),
    Thread(Thread),
    ThreadGone(ThreadId),
    Turn(Turn),
    /// A message that never left. It had no step.
    TurnGone(ThreadId, TurnId),
    Step(Step),
    Decision(Decision),
    Checkpoint(Checkpoint),
    CheckpointGone(CheckpointId),
    Pull(Box<Pull>),
    PullGone(PullId),
    Ticket(Box<Ticket>),
    TicketGone(TicketId),
    Work(Box<Work>),
    WorkGone(WorkId),
    Todo(Todo),
    TodoGone(TodoId),
    Message(ReviewMessage),
    MessageGone(PullId, MessageId),
    Delivery(Delivery),
    Post(Post),
    Fault(Fault),
    FaultGone(FaultId),
}

impl Change {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Workspace(_) => "workspace",
            Self::WorkspaceGone(_) => "workspace_gone",
            Self::Repo(_) => "repo",
            Self::RepoGone(_) => "repo_gone",
            Self::Settings(_) => "settings",
            Self::Thread(_) => "thread",
            Self::ThreadGone(_) => "thread_gone",
            Self::Turn(_) => "turn",
            Self::TurnGone(..) => "turn_gone",
            Self::Step(_) => "step",
            Self::Decision(_) => "decision",
            Self::Checkpoint(_) => "checkpoint",
            Self::CheckpointGone(_) => "checkpoint_gone",
            Self::Pull(_) => "pull",
            Self::PullGone(_) => "pull_gone",
            Self::Ticket(_) => "ticket",
            Self::TicketGone(_) => "ticket_gone",
            Self::Work(_) => "work",
            Self::WorkGone(_) => "work_gone",
            Self::Todo(_) => "todo",
            Self::TodoGone(_) => "todo_gone",
            Self::Message(_) => "message",
            Self::MessageGone(..) => "message_gone",
            Self::Delivery(_) => "delivery",
            Self::Post(_) => "post",
            Self::Fault(_) => "fault",
            Self::FaultGone(_) => "fault_gone",
        }
    }
}

/// What the windows see and the database never stores.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Live {
    /// Text that Claude writes now. `text` goes after what the window already has.
    Text {
        thread: ThreadId,
        turn: TurnId,
        text: String,
    },
    /// The text became a step. The window deletes its live copy.
    TextDone {
        thread: ThreadId,
        turn: TurnId,
    },
    Limits(Limits),
    /// Claude or the engine asks the window to show something in the right panel.
    Show {
        thread: ThreadId,
        target: ShowTarget,
    },
    /// The user clicked on the reminder of the todos.
    ShowTodos,
    FilesChanged {
        repo: RepoId,
        paths: Vec<String>,
    },
    /// `Command::WriteFile` saved this file. It comes before the answer to the command.
    FileSaved {
        repo: RepoId,
        path: String,
        /// The `base` of the next save.
        hash: String,
        /// The same lines as in [`FileText::changed`].
        changed: Vec<(u32, u32)>,
        /// The disk also has changes of Claude, so it is not the text of the window. Read the file again.
        merged: bool,
    },
    RepoStatus {
        repo: RepoId,
        status: RepoStatus,
    },
    Problems {
        repo: RepoId,
        path: String,
        problems: Vec<Problem>,
    },
    Language(LanguageServer),
    Test {
        repo: RepoId,
        path: String,
        line: u32,
        state: TestState,
    },
    Debug {
        repo: RepoId,
        state: DebugState,
    },
    Claude(ClaudeHealth),
    /// What the app needs and whether this computer has it. The engine sends it again when something changes.
    Setup(Vec<SetupItem>),
    /// Claude Code counted what fills the context of a thread. The equipment has estimates until then.
    Weights {
        thread: ThreadId,
        weights: Vec<Weight>,
        servers: Vec<Weight>,
    },
    /// The next version of the app came, moved or failed.
    Update(AppUpdate),
    /// The texts that the app writes are not the same on the disk. A page that shows them asks again.
    PromptsChanged,
    /// A folder of a repository came, went or took the commits of another branch.
    CopiesChanged {
        repo: RepoId,
    },
    /// A window of the build `to` takes the data after the turns that run. Then this engine stops.
    Handover {
        to: String,
    },
    SettingsFile(SettingsFile),
    /// The forge has the answer of `Command::AnswerTalk`, or refused it.
    Answered {
        pull: PullId,
        place: Option<TalkPlace>,
        result: Result<(), Refusal>,
    },
    /// The forge answers again, or it stopped. The engine sends it only when this changes.
    Forge(ServiceRead),
    /// The answer to the link of a pull request that the user pasted.
    LinkRead {
        url: String,
        found: Result<PullId, Refusal>,
    },
    /// The answer to `Command::WatchTicket`.
    TicketFound {
        text: String,
        found: Result<TicketId, Refusal>,
    },
    /// The engine asked the tracker for its tickets.
    TrackerRead(TrackerRead),
    /// The sprints of the followed teams changed, or a team does not answer the user any more.
    Teams(Vec<TeamRead>),
    /// A program reached its limit of memory, or the memory of the computer was full. The turn of a thread that stopped
    /// has it too, in `Turn::failure`.
    MemoryFull(MemoryStop),
    /// Something failed outside a command. The window shows it once.
    Trouble {
        thread: Option<ThreadId>,
        refusal: Refusal,
    },
}

/// The last time that the engine read a service.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceRead {
    /// The last answer. `None` before the first one.
    pub at: Option<Timestamp>,
    /// Why the last read failed.
    pub refusal: Option<Refusal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShowTarget {
    File {
        repo: RepoId,
        path: String,
        line: u32,
        until: Option<u32>,
    },
    Pull {
        pull: PullId,
        path: Option<String>,
        line: Option<u32>,
    },
    /// The page of an error of the app. The user clicked on its notification, so it opens from any page.
    Fault {
        fault: FaultId,
    },
    /// The thread itself, from any page.
    Thread,
}
