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
    FindFile {
        workspace: WorkspaceId,
        text: String,
    },
    Grep(Grep),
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
    /// What people wrote on the pull request, from the forge.
    Talks {
        pull: PullId,
    },
    Templates {
        slug: String,
    },
    /// The texts that the app writes, with the changes of the user.
    Prompts,
    /// What Claude receives if this review starts now.
    ReviewPrompt(ReviewLaunch),
    /// The objectives and the messages of a review. A page of its thread has them too.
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
    /// The terminals that nobody closed, from the oldest.
    Terminals,
    /// All the rows, for a window that opens after the terminal.
    Terminal {
        terminal: TerminalId,
    },
    /// The text between two cells, both included: a column and a row of the visible part. A negative row is above it.
    TerminalText {
        terminal: TerminalId,
        from: (u16, i32),
        to: (u16, i32),
    },
    Search {
        workspace: WorkspaceId,
        text: String,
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
    Changes(Vec<RepoChanges>),
    Files(Vec<FoundFile>),
    Places(Vec<Place>),
    Blame(Vec<BlameLine>),
    Tests(Vec<TestCase>),
    Hover(Option<HoverCard>),
    Completions(Vec<Completion>),
    Fixes(Vec<Fix>),
    Edits(Vec<TextEdit>),
    Diff(Vec<FileDiff>),
    Map(Box<ArchMap>),
    Talks(Vec<Talk>),
    Templates(Vec<ObjectiveTemplate>),
    Prompts(Vec<PromptInfo>),
    Equipment(Box<Equipment>),
    FolderContext(FolderContext),
    Limits(Limits),
    Plan(DeliveryPlan),
    Review(ReviewPage),
    RestorePlan(Vec<RestorePlan>),
    Terminals(Vec<OpenTerminal>),
    Terminal(TerminalFrame),
    Hits(Vec<Hit>),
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
    pub objectives: Vec<Objective>,
    pub messages: Vec<ReviewMessage>,
    /// Text that Claude writes now. The database does not have it.
    pub live: String,
    pub more: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReviewPage {
    pub objectives: Vec<Objective>,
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenTerminal {
    pub terminal: TerminalId,
    pub repo: RepoId,
    /// The title that the program gave.
    pub title: Option<String>,
    pub cols: u16,
    pub rows: u16,
    pub opened_at: Timestamp,
    /// The shell ended, and its last rows are still there.
    pub ended: bool,
    /// The exit code. `None` while the shell runs, or if a signal ended it.
    pub code: Option<i32>,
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
