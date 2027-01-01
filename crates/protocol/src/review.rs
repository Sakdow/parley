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
    /// The repository of the branch, if it is not the one of the pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fork: Option<String>,
    pub base: PullRef,
    pub state: PullState,
    pub draft: bool,
    pub conflict: bool,
    /// The forge cannot merge the branch now, and it can still be at work on the last change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub conflict_unknown: bool,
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
    /// The teams asked for a review.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub teams: Vec<String>,
    /// The people whose last review does not count any more, because someone dismissed it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dismissed: Vec<Reviewer>,
    /// The checks of the head commit. `None` before the app reads them.
    #[serde(default)]
    pub checks: Option<Checks>,
    /// When the app read `checks` the first time. A later read that gives the same ones does not move it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_at: Option<Timestamp>,
    /// Why the last read of the checks failed. `checks` then has the ones of `checks_at`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checks_failed: Option<String>,
    /// The local clone.
    pub repo: Option<RepoId>,
    /// The user keeps it in the sidebar.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    pub review: Review,
}

/// One commit of a pull request, with the first line of its message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullCommit {
    pub sha: String,
    pub title: String,
    pub author: String,
    pub at: Timestamp,
}

/// The newest commits of a pull request, from the oldest, and the number of all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullCommits {
    pub list: Vec<PullCommit>,
    pub count: u32,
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
    /// The commit that the people read, when the pull request has newer ones. The line can have other code now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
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
    /// What must hold after the pull request, in the words of the user. Empty when the user gives nothing.
    #[serde(default)]
    pub intent: String,
    /// Files or one question that Claude looks at first. Empty when the user gives nothing.
    #[serde(default)]
    pub focus: String,
    /// Other repositories that Claude reads. The next pass on the pull request starts with them.
    #[serde(default)]
    pub repos: Vec<RepoId>,
    /// What Claude gave at the end of the last pass. `None` before a pass ends.
    #[serde(default)]
    pub conclusion: Option<Conclusion>,
    /// The merge or the close that the user asked for. It goes when the forge did it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<PullEnd>,
    /// The general message of the last send. It comes back when the user takes the review back.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sent_general: String,
    /// The commit that the user does not merge now. The question comes back with another commit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub merge_later: String,
}

/// The end that the user asked for a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullEnd {
    pub how: EndHow,
    pub state: SendState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EndHow {
    Merge,
    Close,
}

impl Pull {
    /// The forge has only these reasons that the app knows before it asks. The others come from its answer.
    pub fn merge_stop(&self) -> Option<MergeStop> {
        match self.state {
            PullState::Open if self.draft => Some(MergeStop::Draft),
            PullState::Open if self.conflict => Some(MergeStop::Conflict),
            PullState::Open => None,
            PullState::Merged | PullState::Closed => Some(MergeStop::Ended),
        }
    }

    /// Its title or its branch has the key of the ticket.
    pub fn names(&self, key: &str) -> bool {
        let is_word = |c: char| c.is_alphanumeric() || c == '-';
        let in_title = self.title.split(|c| !is_word(c)).any(|word| word.eq_ignore_ascii_case(key));
        // A branch often has the title after the key, with the same signs between the words.
        let branch = self.head.branch.to_lowercase();
        let key = key.to_lowercase();
        let in_branch = branch.match_indices(&key).any(|(at, _)| {
            let before = branch[..at].chars().next_back();
            let after = branch[at + key.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        });
        in_title || !key.is_empty() && in_branch
    }

    /// The user added it with its link: nobody asks for a review, and the user did not make it.
    pub fn is_followed(&self) -> bool {
        !self.mine && !self.requested && self.review.stage == ReviewStage::New && self.review.thread.is_none()
    }
}

/// Why a pull request cannot be merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeStop {
    Draft,
    Conflict,
    Ended,
}

/// The end of a pass of Claude. The user reads it before the send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conclusion {
    /// The verdict that Claude proposes. [`Review::verdict`] is the one that the user sends.
    pub verdict: Verdict,
    /// Why, in a few words, for example « 1 blocking point, reproduced ».
    pub reason: String,
    /// What Claude checked and found right.
    pub holds: Vec<String>,
    /// What Claude did not run, and why.
    pub not_run: Vec<String>,
    pub at: Timestamp,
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewMessage {
    pub id: MessageId,
    pub pull: PullId,
    pub anchor: Anchor,
    pub kind: MessageKind,
    pub title: String,
    pub text: String,
    /// The last text that Claude wrote. A text that differs is an edit of the user. `None` for a message of the user.
    pub original: Option<String>,
    /// The kind and the line that Claude gave. `None` for a message of the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrote: Option<Wrote>,
    /// The base and the head commit that the anchor belongs to. `None` for a message that an older version kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<(String, String)>,
    pub proof: Option<Proof>,
    pub state: MessageState,
    /// The user read this point of Claude and keeps it in the review. A message of the user needs no choice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wrote {
    pub kind: MessageKind,
    pub anchor: Anchor,
}

impl ReviewMessage {
    /// The message leaves with the review.
    pub fn goes(&self) -> bool {
        self.is_ready() && (self.kept || self.original.is_none())
    }

    /// The user did not choose yet for this point of Claude. It stays here when the review leaves.
    pub fn is_unread(&self) -> bool {
        self.is_ready() && !self.kept && self.original.is_some()
    }

    fn is_ready(&self) -> bool {
        matches!(self.state, MessageState::Draft | MessageState::Failed { .. })
    }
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
    #[serde(default)]
    pub proven: Proven,
    /// What Claude ran and what it saw. Empty for a point that comes from reading.
    #[serde(default)]
    pub ran: String,
}

/// How sure a point is, from the strongest proof to the weakest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proven {
    /// Claude made the failure happen.
    Reproduced,
    /// Claude ran something that confirms the point.
    Checked,
    /// Claude read the code and ran nothing.
    #[default]
    Read,
    /// Claude could not confirm the point. Such a point never blocks the merge.
    Unconfirmed,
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

    /// The message can still leave, so it follows its line.
    pub fn is_waiting(&self) -> bool {
        self.is_editable() || matches!(self, Self::Held { .. } | Self::Sending)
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
    #[serde(default)]
    pub files: MapLevel,
    #[serde(default)]
    pub functions: MapLevel,
    /// The changed files that are not in `files`.
    #[serde(default)]
    pub aside: Vec<Aside>,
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
    /// The line that imports or that calls. Between two modules, only for a link that changes.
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

#[cfg(test)]
mod tests {

    #[test]
    fn a_pull_request_names_its_ticket_in_its_title_or_in_its_branch() {
        let pull = |title: &str, branch: &str| {
            let mut pull = crate::fixtures::pull("p");
            (pull.title, pull.head.branch) = (title.into(), branch.into());
            pull
        };
        for (title, branch) in [
            ("fix(SHOP-12): the total", "topic"),
            ("[shop-12] The total", "topic"),
            ("The total", "fix/SHOP-12-the-total"),
            ("The total", "shop-12"),
        ] {
            assert!(pull(title, branch).names("SHOP-12"), "{title} {branch}");
        }
        for (title, branch) in [("fix(SHOP-123): the total", "topic"), ("The total", "fix/shop-120"), ("A", "ASHOP-12")]
        {
            assert!(!pull(title, branch).names("SHOP-12"), "{title} {branch}");
        }
        assert!(!pull("The total", "topic").names(""));
    }
}
