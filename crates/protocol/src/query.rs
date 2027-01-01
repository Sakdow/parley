use crate::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What a window asks to read. A query changes nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Query {
    /// Everything but the content of the threads.
    Snapshot,
    /// The last turns of a thread, or the turns before `before`.
    Thread {
        thread: ThreadId,
        before: Option<u32>,
        limit: u32,
    },
    /// The last turns of the thread that a new window shows first, as `Thread` gives them. A window asks for it with
    /// the snapshot, before it knows the threads.
    Opening {
        limit: u32,
    },
    Blob {
        hash: String,
    },
    /// An image that a tool gave back, by its hash in `Blob::images`.
    OutputImage {
        hash: String,
    },
    Discover {
        roots: Vec<PathBuf>,
    },
    Sessions {
        workspace: WorkspaceId,
    },
    RepoStatus {
        repo: RepoId,
    },
    /// Whether the folder of the repository is gone, and the folders that hold the same repository.
    MovedRepo {
        repo: RepoId,
    },

    Tree {
        repo: RepoId,
        folder: String,
    },
    File {
        repo: RepoId,
        path: String,
        rev: Option<String>,
    },
    Changes {
        thread: ThreadId,
    },
    /// The files on the disk against a checkpoint: what its turn changed, and what came after it.
    ChangesSince {
        checkpoint: CheckpointId,
    },
    /// The files on the disk against the first checkpoint of the thread: all that changed since it started,
    /// committed or not.
    AllChanges {
        thread: ThreadId,
    },
    /// The folders of the repositories of a workspace: those of the user and the worktrees.
    Copies {
        workspace: WorkspaceId,
    },
    /// What is not committed in one folder. With `all`, what its branch changes too.
    CopyChanges {
        copy: RepoId,
        all: bool,
    },
    /// The place of a folder on the disk, in bytes. It reads each file, so it can take seconds.
    CopySize {
        copy: RepoId,
    },
    FindFile {
        workspace: WorkspaceId,
        text: String,
    },
    Grep(Grep),
    /// The functions and the types of a repository whose name holds the text.
    Names {
        repo: RepoId,
        text: String,
        limit: u32,
    },
    /// The names that one file declares. `text` is the text of the file if it is not the one of the disk.
    Symbols {
        repo: RepoId,
        path: String,
        #[serde(default)]
        text: Option<String>,
    },
    Blame {
        repo: RepoId,
        path: String,
    },
    Tests {
        repo: RepoId,
        path: String,
    },

    Hover {
        at: Place,
        text: Option<String>,
    },
    /// In these queries, `text` is the text of the file if it is not the one of the disk.
    Definition {
        at: Place,
        #[serde(default)]
        text: Option<String>,
    },
    References {
        at: Place,
        #[serde(default)]
        text: Option<String>,
    },
    Complete {
        at: Place,
        text: String,
    },
    Fixes {
        problem: Problem,
        #[serde(default)]
        text: Option<String>,
    },
    /// The edits of the file of `at` are for `text`, and those of the other files are for the disk.
    RenameEdits {
        at: Place,
        name: String,
        #[serde(default)]
        text: Option<String>,
    },
    Format {
        repo: RepoId,
        path: String,
        text: String,
    },

    PullDiff {
        pull: PullId,
    },
    PullMap {
        pull: PullId,
    },
    /// The last commits of the pull request, from the forge.
    Commits {
        pull: PullId,
    },
    /// What people wrote on the pull request, from the forge.
    Talks {
        pull: PullId,
    },
    /// The comments and the history of a ticket, and the statuses that it can take, from the tracker.
    Ticket {
        ticket: TicketId,
    },
    /// The people that the tracker accepts on a ticket.
    People {
        ticket: TicketId,
        text: String,
    },
    /// The names that a ticket can take in the tracker.
    Statuses,
    /// The boards of the tracker whose name has the text, for a team to follow.
    Boards {
        text: String,
    },
    /// The texts that the app writes, with the changes of the user.
    Prompts,
    /// The profiles that the repositories of a workspace share in `.claude/agents`.
    SharedProfiles {
        workspace: WorkspaceId,
    },
    /// The messages of a review. A page of its thread has them too.
    Review {
        pull: PullId,
    },

    Equipment {
        thread: ThreadId,
    },
    FolderContext {
        repo: RepoId,
        folder: String,
    },
    LimitsDetail,
    Plan {
        thread: ThreadId,
    },
    /// What `Command::Restore` changes on the disk.
    RestorePlan {
        checkpoint: CheckpointId,
    },
    Search {
        workspace: WorkspaceId,
        text: String,
    },
    /// The answered questions of Claude, the last answer first. `before` gives the ones after a page.
    Questions {
        workspace: WorkspaceId,
        /// Only the questions of this conversation.
        #[serde(default)]
        thread: Option<ThreadId>,
        text: String,
        before: Option<Timestamp>,
        limit: u32,
    },
    EngineStats,
    Memory,
    /// Writes the last operations of the engine in a file for a trace viewer. The answer is the path.
    Trace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grep {
    pub repos: Vec<RepoId>,
    pub pattern: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
    pub globs: Vec<String>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Snapshot(Box<Snapshot>),
    Thread(Box<ThreadPage>),
    Text(String),
    Repos(Vec<FoundRepo>),
    Sessions(Vec<PastSession>),
    RepoStatus(RepoStatus),
    Moved(MovedRepo),
    Tree(Vec<TreeEntry>),
    File(FileText),
    Image(ImageInfo),
    Changes(Vec<RepoChanges>),
    Copies(Vec<RepoCopy>),
    Size(u64),
    Files(Vec<FoundFile>),
    Places(Vec<Place>),
    Symbols(Vec<Symbol>),
    Blame(Vec<BlameLine>),
    Tests(Vec<TestCase>),
    Hover(Option<HoverCard>),
    Completions(Vec<Completion>),
    Fixes(Vec<Fix>),
    Edits(Vec<TextEdit>),
    Diff(Vec<FileDiff>),
    Map(Box<ArchMap>),
    Commits(PullCommits),
    Talks(Vec<Talk>),
    Ticket(Box<TicketPage>),
    People(Vec<Person>),
    Statuses(Vec<TicketStatus>),
    Boards(Vec<TrackerBoard>),
    Prompts(Vec<PromptInfo>),
    Profiles(Vec<SharedProfile>),
    Equipment(Box<Equipment>),
    FolderContext(FolderContext),
    Limits(Limits),
    Plan(DeliveryPlan),
    Review(ReviewPage),
    RestorePlan(Vec<RestorePlan>),
    Hits(Vec<Hit>),
    Questions(QuestionPage),
    Stats(EngineStats),
    Memory(Box<MemoryReport>),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The position in the journal. The window asks for the changes after it.
    pub seq: u64,
    pub workspaces: Vec<Workspace>,
    pub repos: Vec<Repo>,
    pub threads: Vec<Thread>,
    pub decisions: Vec<Decision>,
    pub pulls: Vec<Pull>,
    #[serde(default)]
    pub tickets: Vec<Ticket>,
    #[serde(default)]
    pub works: Vec<Work>,
    #[serde(default)]
    pub todos: Vec<Todo>,
    pub faults: Vec<Fault>,
    pub settings: Settings,
    #[serde(default)]
    pub settings_file: SettingsFile,
    pub limits: Option<Limits>,
    pub claude: ClaudeHealth,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeHealth {
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    /// The oldest version the app was tested with.
    pub wanted: String,
    pub ok: bool,
    /// What its last session offered, in its order. Empty until a session started.
    #[serde(default)]
    pub models: Vec<ClaudeModel>,
    #[serde(default)]
    pub login: Login,
}

/// The login of Claude Code. The app learns it from the turns: Claude Code does not say when a login is too old.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Login {
    /// No turn failed for the login.
    #[default]
    Fine,
    Out,
    /// Claude Code waits for the user in the browser.
    Waiting,
    /// The sign-in ended without a login.
    Failed {
        reason: String,
    },
}

/// A model that Claude Code offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaudeModel {
    /// What `--model` and `set_model` take. An alias such as `opus` names the newest version of its family.
    pub value: String,
    pub name: String,
    pub text: String,
    /// The model that the value names today.
    pub resolved: String,
    /// Claude Code keeps it for who needs it. A newer model of its family does the same work.
    pub older: bool,
    /// Empty when the model takes no effort.
    pub efforts: Vec<Effort>,
}

impl ClaudeModel {
    /// The value of a thread names this model, by its alias or by the model that the alias names.
    pub fn is(&self, value: &str) -> bool {
        self.value == value || self.resolved == value
    }
}

impl ClaudeHealth {
    /// False until the engine looked for the program, so nothing can be missing yet.
    pub fn is_checked(&self) -> bool {
        !self.wanted.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThreadPage {
    pub thread: Thread,
    pub turns: Vec<Turn>,
    pub steps: Vec<Step>,
    pub decisions: Vec<Decision>,
    pub checkpoints: Vec<Checkpoint>,
    pub deliveries: Vec<Delivery>,
    #[serde(default)]
    pub posts: Vec<Post>,
    pub messages: Vec<ReviewMessage>,
    /// Text that Claude writes now. The database does not have it.
    pub live: String,
    pub more: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewPage {
    pub messages: Vec<ReviewMessage>,
}

/// The effect of a restore on one repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestorePlan {
    pub repo: RepoId,
    /// The files that change.
    pub files: Vec<FileStat>,
    /// The files that the checkpoint did not save, with the reason.
    pub skipped: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundRepo {
    pub name: String,
    pub path: PathBuf,
    pub last_commit: Option<Timestamp>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MovedRepo {
    pub missing: bool,
    /// The folders that hold the same history, found where the app looks for repositories.
    pub candidates: Vec<FoundRepo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastSession {
    pub session: String,
    pub title: String,
    pub cwd: PathBuf,
    pub at: Timestamp,
    pub turns: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundFile {
    pub repo: RepoId,
    pub path: String,
    /// Byte ranges in `path` that match the text.
    pub hits: Vec<(u32, u32)>,
}

/// One line of the palette.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hit {
    Thread {
        thread: ThreadId,
        title: String,
        excerpt: String,
    },
    File(FoundFile),
    Pull {
        pull: PullId,
        title: String,
    },
    /// A commit, a pull request or a rule that a thread made.
    Work {
        thread: ThreadId,
        label: String,
        url: Option<String>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineStats {
    pub pid: u32,
    pub uptime_secs: u64,
    pub memory_bytes: u64,
    pub db_bytes: u64,
    pub blob_bytes: u64,
    pub claude_processes: u32,
    pub windows: u32,
    pub journal_rows: u64,
    /// Name, count, median and 99th percentile in microseconds.
    pub timings: Vec<(String, u64, u64, u64)>,
}
