use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pull {
    pub id: PullId,
    /// `owner/name` on the forge.
    pub slug: String,
    pub number: u32,
    pub title: String,
    pub body: String,
    pub url: String,
    pub author: String,
    pub mine: bool,
    /// The forge asks the user for a review.
    pub requested: bool,
    pub head: PullRef,
    pub base: PullRef,
    pub state: PullState,
    pub draft: bool,
    pub conflict: bool,
    pub labels: Vec<String>,
    pub added: u32,
    pub removed: u32,
    pub files: u32,
    pub commits: u32,
    /// Remarks of other people that wait for an answer.
    pub remarks: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// When the pull request was merged or closed.
    #[serde(default)]
    pub closed_at: Option<Timestamp>,
    #[serde(default)]
    pub merged_by: Option<String>,
    #[serde(default)]
    pub assignees: Vec<String>,
    #[serde(default)]
    pub milestone: Option<String>,
    /// The people asked for a review and the people who wrote one, the author excepted.
    #[serde(default)]
    pub reviewers: Vec<Reviewer>,
    /// The checks of the head commit. `None` before the app reads them.
    #[serde(default)]
    pub checks: Option<Checks>,
    /// The local clone.
    pub repo: Option<RepoId>,
    pub review: Review,
}

/// The messages on one line of the code, or one message of the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Talk {
    /// `None` in the conversation.
    pub place: Option<TalkPlace>,
    /// From the oldest.
    pub remarks: Vec<Remark>,
    pub resolved: bool,
    /// Someone else wrote last, and the user did not answer.
    pub waits: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TalkPlace {
    pub path: String,
    pub side: DiffSide,
    pub line: u32,
}

/// What one person wrote on a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remark {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub at: Timestamp,
    pub url: String,
    /// The decision of the review that has this text, for the text at the top of a review.
    pub verdict: Option<Verdict>,
    /// The user wrote it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mine: bool,
}

/// Where one person stands on a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reviewer {
    pub login: String,
    pub state: ReviewerState,
    /// When the person wrote the review that gives the state. `None` for a request.
    pub at: Option<Timestamp>,
    /// The review is about a commit before the head.
    pub old: bool,
}

/// From the state that blocks the most to the one that blocks the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewerState {
    ChangesRequested,
    Asked,
    Commented,
    Approved,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checks {
    /// `None` if nothing runs on this commit.
    pub state: Option<CheckState>,
    pub all: Vec<Check>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
    pub detail: String,
    pub url: String,
}

/// From the state that blocks the most to the one that blocks the least.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    Failure,
    Pending,
    Warning,
    Success,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRef {
    pub branch: String,
    pub sha: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullState {
    Open,
    Merged,
    Closed,
}

/// What the app knows about the review of a pull request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Review {
    /// The thread that holds the conversation of the review.
    pub thread: Option<ThreadId>,
    /// The work thread the review is joined to. One at a time.
    pub joined: Option<ThreadId>,
    pub stage: ReviewStage,
    /// The message at the top of the review.
    pub general: String,
    pub verdict: Verdict,
    /// Files the user marked as read.
    pub read: Vec<String>,
    pub sent_at: Option<Timestamp>,
    #[serde(default)]
    pub send: SendState,
    /// Removed names the user does not want to see on the map.
    pub ignored_names: Vec<String>,
}

/// The last send of a review. A send with no message still has the general message or the verdict.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    #[default]
    Idle,
    /// The send starts at `at`. The user can cancel until then.
    Held {
        at: Timestamp,
        whole: bool,
    },
    Sending,
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStage {
    #[default]
    New,
    Running,
    /// Messages wait for the user.
    Ready,
    Sent,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    #[default]
    Comment,
    Approve,
    RequestChanges,
}

/// A sentence that is true or false. Claude answers it first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Objective {
    pub id: ObjectiveId,
    pub pull: PullId,
    pub title: String,
    pub detail: String,
    /// Other repositories that Claude can read.
    pub repos: Vec<RepoId>,
    pub turn: Option<TurnId>,
    /// The text that the user wrote for this review only, in place of the configured one.
    #[serde(default)]
    pub prompt: Option<String>,
    pub answer: Option<ObjectiveAnswer>,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectiveAnswer {
    pub verdict: Truth,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Truth {
    Yes,
    No,
    Unproven,
}

/// An objective the user can start again on another pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectiveTemplate {
    pub key: String,
    pub title: String,
    pub detail: String,
    pub builtin: bool,
    /// The user changed the words of an objective of the app.
    #[serde(default)]
    pub changed: bool,
    pub uses: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewMessage {
    pub id: MessageId,
    pub pull: PullId,
    pub objective: Option<ObjectiveId>,
    pub anchor: Anchor,
    pub kind: MessageKind,
    pub title: String,
    pub text: String,
    /// What Claude wrote first. `None` for a message of the user.
    pub original: Option<String>,
    pub proof: Option<Proof>,
    /// Not related to the objective. It leaves only if the user adds it.
    pub aside: bool,
    pub state: MessageState,
    pub at: Timestamp,
}

/// The line a message sits on.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Anchor {
    pub path: String,
    pub side: DiffSide,
    pub line: u32,
    /// The text of the line. It finds the line again when the pull request changes.
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffSide {
    Old,
    New,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    Blocking,
    Issue,
    Question,
    Suggestion,
    Nitpick,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    pub repo: Option<String>,
    pub path: String,
    pub line: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageState {
    Draft,
    /// The send starts at `at`. The user can cancel until then.
    Held {
        at: Timestamp,
    },
    Sending,
    Sent {
        at: Timestamp,
        remote: u64,
    },
    Discarded,
    /// The line is gone from the pull request.
    Lost,
    Failed {
        reason: String,
    },
}

impl MessageState {
    /// The user can still change or send the message.
    pub fn is_editable(&self) -> bool {
        matches!(self, Self::Draft | Self::Lost | Self::Failed { .. })
    }
}

/// The modules of a repository before and after a pull request. The engine computes it without AI.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ArchMap {
    pub modules: Vec<Module>,
    pub links: Vec<Link>,
    pub removed: Vec<RemovedName>,
    pub points: Vec<Point>,
    /// Languages with changed files that the map cannot read.
    pub unread: Vec<String>,
    pub took_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Module {
    /// The path of the file or of the folder, relative to the repository.
    pub id: String,
    pub label: String,
    /// Number of files. More than 1 for a folder group.
    pub files: u32,
    pub lines_before: u32,
    pub lines_after: u32,
    pub added: u32,
    pub removed: u32,
    pub change: Change3,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change3 {
    #[default]
    Same,
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub change: Change3,
    /// The import line, for an added or a removed link.
    pub line: Option<Anchor>,
}

/// A name that the pull request deletes, and the code that still reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedName {
    pub name: String,
    pub anchor: Anchor,
    pub readers: Vec<Reader>,
    /// A word that many files contain. It goes to the bottom of the list.
    pub common: bool,
    pub ignored: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reader {
    pub repo: String,
    pub path: String,
    pub line: u32,
    pub text: String,
}

/// A change of the architecture that the user must judge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub kind: PointKind,
    pub subject: String,
    pub anchor: Option<Anchor>,
    /// From 0 to 100. The list starts with the highest.
    pub risk: u8,
    pub message: Option<MessageId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointKind {
    NewLink { from: String, to: String, against: bool },
    StillRead { name: String, readers: u32 },
    NewDependency { name: String },
    Schema,
}
