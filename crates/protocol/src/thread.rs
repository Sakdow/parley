use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// A conversation and its subjects, bound to one Claude Code session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub id: ThreadId,
    pub workspace: WorkspaceId,
    pub kind: ThreadKind,
    pub title: String,
    #[serde(deserialize_with = "known_subjects")]
    pub subjects: Vec<Subject>,
    pub mode: Mode,
    /// `None` uses the default model of Claude Code.
    pub model: Option<String>,
    /// `None` uses the default effort of Claude Code.
    #[serde(default)]
    pub effort: Option<Effort>,
    pub status: ThreadStatus,
    pub activity: Activity,
    pub session: Option<String>,
    /// Where Claude runs. It is a worktree if another thread already writes in the repository.
    pub cwd: Option<PathBuf>,
    /// MCP servers the user cut for this thread.
    pub muted: Vec<String>,
    pub fill: Option<ContextFill>,
    /// The subagents and the background commands that work now.
    #[serde(default)]
    pub launched: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub archived: bool,
    /// The next start of Claude Code keeps the conversation only until this point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_at: Option<ResumeAt>,
    /// The thread that this one continues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branched_from: Option<Branched>,
    /// What the user wrote in the message box and did not send.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    /// The pull request that the last delivery of the thread opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered: Option<PullId>,
}

/// A message that waits in the message box of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub text: String,
    /// The last change of the text.
    pub at: Timestamp,
}

/// Where the next start of Claude Code takes the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeAt {
    /// The last message of Claude that the conversation keeps.
    pub message: String,
    /// The conversation continues under a new identifier, and the old conversation stays with its thread.
    pub fork: bool,
}

/// The thread that a thread continues, and its turn where they part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branched {
    pub thread: ThreadId,
    pub turn: u32,
}

/// How much Claude thinks before it acts. A higher effort is slower and uses more of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::Xhigh, Self::Max];

    /// The value of `claude --effort`.
    pub fn flag(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}

impl Step {
    /// The call of the subagent that made this step. `None` for the main conversation.
    pub fn parent(&self) -> Option<&str> {
        match &self.body {
            StepBody::Say { parent, .. } | StepBody::Think { parent, .. } => parent.as_deref(),
            StepBody::Tool(tool) => tool.parent.as_deref(),
            StepBody::Raw { .. } => None,
        }
    }
}

impl Thread {
    pub fn repos(&self) -> impl Iterator<Item = &RepoId> {
        self.subjects.iter().filter_map(|s| match s {
            Subject::Repo { repo } => Some(repo),
            _ => None,
        })
    }

    pub fn pulls(&self) -> impl Iterator<Item = &PullId> {
        self.subjects.iter().filter_map(|s| match s {
            Subject::Pull { pull } => Some(pull),
            _ => None,
        })
    }

    /// The identifier of the folder where Claude works for this repository: the repository or the worktree of the thread.
    pub fn place_of(&self, repo: &Repo) -> RepoId {
        let first = self.repos().next() == Some(&repo.id);
        match &self.cwd {
            Some(cwd) if first && !cwd.starts_with(&repo.path) => repo.id.in_worktree(&self.id),
            _ => repo.id.clone(),
        }
    }

    pub fn is_review(&self) -> bool {
        matches!(self.kind, ThreadKind::Review { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadKind {
    Work,
    /// The conversation about one pull request. It shows in Reviews, not in the list of threads.
    Review {
        pull: PullId,
    },
    /// The session that studies the errors of the app. It shows in the settings.
    Maintain,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Subject {
    Repo { repo: RepoId },
    Pull { pull: PullId },
}

/// A thread written by another version can have a subject that this one does not know. It reads the others.
fn known_subjects<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Vec<Subject>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Read {
        Known(Subject),
        Other(serde::de::IgnoredAny),
    }
    let read = Vec::<Read>::deserialize(input)?;
    Ok(read
        .into_iter()
        .filter_map(|subject| if let Read::Known(subject) = subject { Some(subject) } else { None })
        .collect())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Auto,
    Plan,
}

impl Mode {
    pub const ALL: [Self; 2] = [Self::Auto, Self::Plan];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadStatus {
    Idle,
    Working,
    /// A decision waits for the user.
    Waiting,
    /// The engine stopped during the turn.
    Interrupted {
        at: Timestamp,
    },
    Failed {
        reason: String,
    },
}

/// What the second line of a thread says. The window puts it into words.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    #[default]
    Quiet,
    Thinking,
    Reading {
        files: u32,
    },
    Editing {
        files: u32,
    },
    Running {
        command: String,
    },
    Searching,
    Using {
        tool: String,
    },
    Asking,
    ReadyToShip {
        files: u32,
    },
    Shipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextFill {
    pub used: u32,
    pub size: u32,
}

impl ContextFill {
    pub fn percent(self) -> u32 {
        if self.size == 0 { 0 } else { (self.used as u64 * 100 / self.size as u64) as u32 }
    }
}

/// One message and all that it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub id: TurnId,
    pub thread: ThreadId,
    pub index: u32,
    pub origin: Origin,
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub state: TurnState,
    /// Claude Code has the message. If the turn is still queued, it joins the work at the next step.
    #[serde(default)]
    pub sent: bool,
    pub started_at: Timestamp,
    pub ended_at: Option<Timestamp>,
    pub usage: Option<Usage>,
    pub report: Vec<ReportItem>,
    pub changed: Vec<FileStat>,
    pub checkpoint: Option<CheckpointId>,
    /// Why the turn failed, if it is something that the app knows. `TurnState::Failed` has the same in English words.
    #[serde(default)]
    pub failure: Option<TurnFailure>,
    /// The last message of Claude in the turn. The conversation can start again from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnFailure {
    Memory(MemoryStop),
    /// Claude Code ended with this code. `detail` has its last words.
    Ended {
        code: i32,
        detail: String,
    },
    /// The engine did not send the message, for this reason.
    NotSent(Refusal),
}

impl std::fmt::Display for TurnFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Memory(stop) => stop.fmt(f),
            Self::Ended { code, detail } => write!(f, "Claude Code stopped with the code {code}. {detail}"),
            Self::NotSent(refusal) => write!(f, "The message did not leave. {}", refusal.detail),
        }
    }
}

/// A block of the changes of a turn that the user took out of its file, or put back.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RevertedBlock {
    pub repo: RepoId,
    pub path: String,
    /// The first line of the block in the file with the change.
    pub line: u32,
    /// The function or the class around the block.
    pub context: String,
    /// The block came back.
    pub back: bool,
}

/// What started a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    You,
    /// One pass of Claude on a pull request to review.
    Review {
        pull: PullId,
    },
    /// A review message the user wants to correct in this thread.
    Fix {
        message: MessageId,
    },
    /// The first message of a thread that continues `from` with a summary.
    Fresh {
        from: ThreadId,
    },
    Joined {
        pull: PullId,
    },
    Detached {
        pull: PullId,
    },
    Restored {
        checkpoint: CheckpointId,
        files: u32,
        /// One block of one file. Without it, all the files of the checkpoint came back.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        block: Option<RevertedBlock>,
    },
    /// Claude starts again by itself, because a task in the background ended.
    Background,
    /// An error of the app to study.
    Fault {
        fault: FaultId,
    },
    /// A correction that the user accepted.
    Cure {
        fault: FaultId,
    },
}

impl Origin {
    pub fn calls_claude(&self) -> bool {
        !matches!(self, Self::Joined { .. } | Self::Detached { .. } | Self::Restored { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnState {
    /// Waits for the end of the turn before it.
    Queued,
    Running,
    Done,
    /// The user stopped it.
    Stopped,
    /// The engine or Claude Code stopped before the end.
    Interrupted,
    Failed {
        reason: String,
    },
}

impl TurnState {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attachment {
    File {
        repo: RepoId,
        path: String,
    },
    Lines {
        repo: RepoId,
        path: String,
        from: u32,
        to: u32,
        text: String,
    },
    Skill {
        name: String,
    },
    Image {
        path: PathBuf,
    },
    /// A file outside the repositories, that Claude reads at its place.
    Path {
        path: PathBuf,
    },
}

impl Attachment {
    /// A file of a repository goes with its path in the repository, an image as its pixels, and any other file as
    /// its path.
    pub fn of_path(path: PathBuf, repos: impl IntoIterator<Item = (RepoId, PathBuf)>) -> Self {
        let inside = repos.into_iter().find_map(|(repo, folder)| {
            let inside = path.strip_prefix(&folder).ok()?.to_string_lossy().into_owned();
            Some(Self::File { repo, path: inside })
        });
        let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase());
        let image = matches!(extension.as_deref(), Some("png" | "jpg" | "jpeg" | "gif" | "webp"));
        inside.unwrap_or(if image { Self::Image { path } } else { Self::Path { path } })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStat {
    pub repo: RepoId,
    pub path: String,
    pub added: u32,
    pub removed: u32,
}

/// One line of the report at the end of a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportItem {
    pub kind: ReportKind,
    pub title: String,
    pub detail: String,
    /// What the button sends to Claude.
    pub ask: Option<String>,
    pub files: Vec<String>,
    /// The engine added this line because Claude did not say it.
    pub found: bool,
    pub settled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Done,
    NotDone,
    Unasked,
}

/// One finished or running action in a turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: StepId,
    pub thread: ThreadId,
    pub turn: TurnId,
    pub index: u32,
    pub at: Timestamp,
    pub body: StepBody,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepBody {
    Say {
        text: String,
        /// The call of the subagent that wrote it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    Think {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    Tool(ToolStep),
    /// A message of Claude Code that the app does not know. It shows as it is.
    Raw {
        kind: String,
        json: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolStep {
    pub call: String,
    pub name: String,
    pub verb: ToolVerb,
    /// A path, a command or a pattern. One line.
    pub target: String,
    pub input: Value,
    pub output: Option<Blob>,
    pub state: ToolState,
    pub ended_at: Option<Timestamp>,
    /// The call of the subagent that made this call.
    pub parent: Option<String>,
    /// For a skill, the rule or the message that names it.
    pub cause: Option<String>,
    /// The call goes on in the background after its result, so it can end after its turn.
    #[serde(default)]
    pub background: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolVerb {
    Read,
    Edit,
    Write,
    Run,
    Search,
    Fetch,
    Skill,
    Agent,
    Plan,
    Server,
    App,
    Other,
}

/// The tool that Claude calls when its plan is ready. To accept the plan is to let Claude do it.
pub const PLAN_DONE: &str = "ExitPlanMode";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Running,
    Done,
    Failed,
    Refused,
}

/// A long output. The text stays in the database up to 64 KB, then in a file named by its hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blob {
    pub head: String,
    pub bytes: u64,
    pub hash: Option<String>,
    /// The engine cut the output at the size limit.
    pub cut: bool,
}

impl Blob {
    pub fn inline(text: impl Into<String>) -> Self {
        let head = text.into();
        Self { bytes: head.len() as u64, head, hash: None, cut: false }
    }
}

/// A question that waits for the answer of the user. It lives outside the turn that made it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub id: DecisionId,
    pub workspace: WorkspaceId,
    pub thread: Option<ThreadId>,
    pub turn: Option<TurnId>,
    pub kind: DecisionKind,
    pub created_at: Timestamp,
    pub answer: Option<Answer>,
    pub answered_at: Option<Timestamp>,
    /// Claude Code no longer waits for the answer.
    pub expired: bool,
}

impl Decision {
    pub fn is_open(&self) -> bool {
        self.answer.is_none() && !self.expired
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionKind {
    Permission {
        call: String,
        tool: String,
        verb: ToolVerb,
        target: String,
        input: Value,
        /// The permission rule that "always" writes.
        rule: Option<Value>,
    },
    Question {
        text: String,
        choices: Vec<Choice>,
        many: bool,
    },
    Rule(ProposedRule),
    /// A line of a rule that is no longer true.
    Stale(StaleLine),
    PullArrived {
        pull: PullId,
    },
    MessagesReady {
        pull: PullId,
        count: u32,
    },
    FaultStudied {
        fault: FaultId,
    },
    /// The user and Claude changed the same lines.
    Conflict {
        repo: RepoId,
        path: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedRule {
    pub repo: RepoId,
    /// The folder the rule covers, relative to the repository. Empty for the whole repository.
    pub folder: String,
    /// Where the file goes, relative to the repository.
    pub path: String,
    pub text: String,
    pub reason: String,
    pub covers: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StaleLine {
    pub repo: RepoId,
    pub path: String,
    pub line: u32,
    pub text: String,
    pub finding: Finding,
    /// The whole line with its correction, if the app finds it without a guess.
    #[serde(default)]
    pub proposal: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Finding {
    MissingFile {
        name: String,
    },
    MissingCommand {
        name: String,
    },
    NeverLoaded {
        days: u32,
    },
    /// The rule says that something does not exist, and it does.
    Contradicted {
        by: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Allow {
        always: bool,
    },
    Deny {
        reason: Option<String>,
    },
    Choose {
        picked: Vec<u32>,
        text: Option<String>,
    },
    SaveRule {
        text: String,
    },
    Keep {
        side: Side,
    },
    /// The user read it. Nothing starts.
    Dismiss,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Yours,
    Claude,
}

/// The state of the files before a turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    pub id: CheckpointId,
    pub thread: ThreadId,
    pub turn: TurnId,
    pub repos: Vec<(RepoId, String)>,
    pub at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_becomes_a_file_of_its_repository_an_image_or_a_path() {
        let repos = || [(RepoId::from("repo_a"), PathBuf::from("/code/a"))];
        let file = Attachment::of_path("/code/a/src/main.rs".into(), repos());
        assert_eq!(file, Attachment::File { repo: "repo_a".into(), path: "src/main.rs".into() });
        let image = Attachment::of_path("/home/me/shot.PNG".into(), repos());
        assert_eq!(image, Attachment::Image { path: "/home/me/shot.PNG".into() });
        let log = Attachment::of_path("/home/me/server.log".into(), repos());
        assert_eq!(log, Attachment::Path { path: "/home/me/server.log".into() });
    }
}
