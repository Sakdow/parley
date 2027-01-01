use crate::*;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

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
    /// The worktrees of the thread in its other repositories. A repository that is not here uses the folder of the user.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<RepoId, PathBuf>,
    /// MCP servers the user cut for this thread.
    pub muted: Vec<String>,
    pub fill: Option<ContextFill>,
    /// The subagents and the background commands that work now.
    #[serde(default)]
    pub launched: u32,
    /// The questions of its subagents that wait for the user, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<Post>,
    /// The names of the subagents that work now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
    /// The last subagents, the oldest first. A message can start each one again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub helpers: Vec<Helper>,
    /// Since when Claude, or what it launched, works without a pause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub busy_since: Option<Timestamp>,
    /// The user gave the title, so Claude does not name the thread.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub archived: bool,
    /// The next start of Claude Code keeps the conversation only until this point.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_at: Option<ResumeAt>,
    /// When the work that a limit of the plan stopped starts again. Read it with `goes_on`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goes_on_at: Option<Timestamp>,
    /// The starts that the app did alone since this limit, without an answer of Claude.
    #[serde(default)]
    pub tries: u32,
    /// The files that messages changed before the user took these messages out. Claude learns them with the next message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unseen: Vec<String>,
    /// The same files, which stay files of Claude. A delivery of the thread and a restore know them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<LeftFile>,
    /// The thread that this one continues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branched_from: Option<Branched>,
    /// What the user wrote in the message box and did not send.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    /// The pull request that the last delivery of the thread opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered: Option<PullId>,
    /// The link of the thread to claude.ai and the Claude app. It ends with the process of Claude Code.
    #[serde(default, skip_serializing_if = "Remote::is_off")]
    pub remote: Remote,
    /// The user keeps it at the top of the sidebar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// The work on a ticket that this conversation holds. The page of the ticket shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<WorkId>,
}

/// Remote Control: the user follows and drives the thread from claude.ai or the Claude app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum Remote {
    #[default]
    Off,
    Connecting,
    /// `url` opens the session in claude.ai. The Claude app lists it too.
    On {
        url: String,
    },
    Failed {
        error: String,
    },
}

impl Remote {
    pub fn is_off(&self) -> bool {
        *self == Self::Off
    }

    /// The user wants the link, so a new process of Claude Code connects again.
    pub fn is_wanted(&self) -> bool {
        matches!(self, Self::Connecting | Self::On { .. })
    }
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

/// A file that stays changed after the message that changed it left the thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftFile {
    /// The index of the first turn that left.
    pub turn: u32,
    pub repo: RepoId,
    pub path: String,
}

/// The thread that a thread continues, and its turn where they part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branched {
    pub thread: ThreadId,
    pub turn: u32,
    /// The last turn that Claude answered up to `turn`. The copy knows nothing of a later message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<u32>,
    /// The pull request of the review that the copy continues. The copy only reads it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<PullId>,
    /// The work that the copy continues. The copy reads its ticket, and gives no result of a step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work: Option<WorkId>,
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

impl Thread {
    /// When Claude goes on alone. A stop, a new message and the archive end this wait.
    pub fn goes_on(&self) -> Option<Timestamp> {
        self.goes_on_at.filter(|_| matches!(self.status, ThreadStatus::Failed { .. }) && !self.archived)
    }

    /// The user stopped `last`, the last turn, or the wait for the end of its limit. A review and a work have their own
    /// way to go on.
    pub fn is_paused(&self, last: &Turn) -> bool {
        let is_plain = self.reviewed().is_none() && self.work.is_none();
        is_plain && self.status == ThreadStatus::Idle && (last.is_paused() || last.state.is_limited())
    }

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

    /// The folder that the thread took for this repository. Without one, Claude works in the folder of the user.
    pub fn folder_of(&self, repo: &RepoId) -> Option<&PathBuf> {
        if self.repos().next() == Some(repo) { self.cwd.as_ref() } else { self.folders.get(repo) }
    }

    /// The identifier of the folder where Claude works for this repository: the repository or the worktree of the thread.
    pub fn place_of(&self, repo: &Repo) -> RepoId {
        match self.folder_of(&repo.id) {
            Some(folder) if !folder.starts_with(&repo.path) => repo.id.in_worktree(&self.id),
            _ => repo.id.clone(),
        }
    }

    /// The lists show it. The conversation of a review is on the page of its pull request, and the one of a work on the
    /// page of its ticket.
    pub fn has_own_row(&self) -> bool {
        self.kind == ThreadKind::Work && self.work.is_none()
    }

    /// The user talks with Claude about anything, without code.
    pub fn is_talk(&self) -> bool {
        self.has_own_row() && self.repos().next().is_none()
    }

    pub fn is_review(&self) -> bool {
        matches!(self.kind, ThreadKind::Review { .. })
    }

    /// The pull request that the conversation is about: the one of a review or of a copy of a review.
    pub fn reviewed(&self) -> Option<&PullId> {
        match &self.kind {
            ThreadKind::Review { pull } => Some(pull),
            _ => self.branched_from.as_ref()?.pull.as_ref(),
        }
    }

    /// Claude and its subagents that work now, without the commands. Claude works too while it waits for what it started.
    pub fn agents_at_work(&self) -> usize {
        let leads = match self.status {
            ThreadStatus::Working => true,
            ThreadStatus::Waiting => false,
            _ => self.launched > 0,
        };
        usize::from(leads) + self.agents.len()
    }

    /// The work that the conversation is about: its own, or the one of the conversation that it copies.
    pub fn worked(&self) -> Option<&WorkId> {
        self.work.as_ref().or_else(|| self.branched_from.as_ref()?.work.as_ref())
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
    /// Claude Code waits for the hooks of `event`, such as `Stop`, with no tool at work.
    Hook {
        event: String,
    },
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
    /// Claude read the message in the middle of its work, so its answer can come before the end of the turn.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub during: bool,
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
    /// Claude summarized its context in this turn, so it has only a summary of what comes before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summarized: bool,
    /// The step of the work that this message starts. The text has only the words of the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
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
    /// A post of the user to the agents that no working agent reads, so Claude gets it.
    Post {
        post: PostId,
    },
    /// A message that the user wrote in claude.ai or the Claude app, through Remote Control.
    Remote,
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

impl Turn {
    /// The command of Claude Code that the message starts with, or an empty text.
    pub fn command(&self) -> &str {
        let picked = self.attachments.iter().find_map(|attachment| match attachment {
            Attachment::Skill { name } => Some(name.as_str()),
            _ => None,
        });
        picked.or_else(|| self.text.strip_prefix('/')?.split_whitespace().next()).unwrap_or_default()
    }

    /// Claude read the message of this turn, which is over. A turn that ended before an answer can have a message that
    /// never left. Claude Code answers itself to a command that it does not know.
    pub fn has_read(&self, finished: bool) -> bool {
        self.reply.is_some() || finished && self.command().is_empty()
    }
}

/// The command of Claude Code that replaces the conversation with its summary.
const SUMMARIZE: &str = "compact";

impl Turn {
    /// Claude does not have the message.
    pub fn is_not_sent(&self) -> bool {
        matches!(self.failure, Some(TurnFailure::NotSent(_)))
    }

    /// The user stopped the thread before Claude had this message.
    pub fn is_held(&self) -> bool {
        self.state == TurnState::Stopped && !self.sent
    }

    /// Claude writes a summary of the conversation, which then takes its place.
    pub fn summarizes(&self) -> bool {
        self.command() == SUMMARIZE
    }

    /// The user stopped Claude in this turn, and Claude can go on. A summary that stopped leaves nothing to go on with.
    pub fn is_paused(&self) -> bool {
        self.is_held() || self.state == TurnState::Stopped && !self.summarizes()
    }
}

/// The reason of a turn that failed because Claude Code has no login that works. The user reads it.
pub const SIGNED_OUT: &str = "Claude is signed out";
/// The reason of a turn that a limit of the plan stopped. The user reads it.
pub const LIMIT_REACHED: &str = "Your plan reached its limit";

impl TurnState {
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }

    pub fn is_signed_out(&self) -> bool {
        matches!(self, Self::Failed { reason } if reason == SIGNED_OUT)
    }

    pub fn is_limited(&self) -> bool {
        matches!(self, Self::Failed { reason } if reason == LIMIT_REACHED)
    }
}

impl ThreadStatus {
    pub fn is_signed_out(&self) -> bool {
        matches!(self, Self::Failed { reason } if reason == SIGNED_OUT)
    }

    pub fn is_limited(&self) -> bool {
        matches!(self, Self::Failed { reason } if reason == LIMIT_REACHED)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
        /// The change removed these lines, so the numbers are the ones of the file before it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        old: bool,
        /// The comment of a review that the message is about.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        comment: Option<MessageId>,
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
    pub fn lines(repo: RepoId, path: String, (from, to): (u32, u32), text: String) -> Self {
        Self::Lines { repo, path, from, to, text, old: false, comment: None }
    }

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
    /// The name of the file before the turn, if the turn renamed it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    pub added: u32,
    pub removed: u32,
}

/// One line of what Claude says that a turn did. Ship proposes the texts of the commit and of the pull request from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportItem {
    pub kind: ReportKind,
    pub title: String,
    pub detail: String,
    /// The installed release cannot read a line without `files`, `found` and `settled`.
    #[serde(default)]
    pub ask: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub found: bool,
    /// The installed release sets it when the user asks for the missing part. Ship then leaves the line out.
    #[serde(default)]
    pub settled: bool,
}

impl ReportItem {
    pub fn new(kind: ReportKind, title: impl Into<String>, detail: impl Into<String>) -> Self {
        let (title, detail) = (title.into(), detail.into());
        Self { kind, title, detail, ask: None, files: Vec::new(), found: false, settled: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportKind {
    Done,
    NotDone,
    Unasked,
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

/// A subagent that Claude can write to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Helper {
    /// The name that Claude Code gives it.
    pub id: String,
    pub call: String,
    pub name: String,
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
