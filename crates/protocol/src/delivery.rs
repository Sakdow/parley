use crate::*;
use serde::{Deserialize, Serialize};

/// The steps that send the work of a thread. Nothing starts before the user clicks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeliveryPlan {
    pub thread: ThreadId,
    /// In the order of the send.
    pub repos: Vec<RepoDelivery>,
    pub follow: bool,
    /// What the user must know before the send.
    #[serde(default)]
    pub risks: Vec<DeliveryRisk>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryRisk {
    /// No test ran after the last change.
    NotTested { repo: RepoId },
    /// The line looks like a password, a token or a private key. `what` names the kind and never the value.
    Secret { repo: RepoId, path: String, line: u32, what: String },
    /// The base changed the same lines, so the branch does not merge.
    Conflict { repo: RepoId, paths: Vec<String> },
}

impl DeliveryRisk {
    pub fn repo(&self) -> &RepoId {
        match self {
            Self::NotTested { repo } | Self::Secret { repo, .. } | Self::Conflict { repo, .. } => repo,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepoDelivery {
    pub repo: RepoId,
    pub branch: String,
    pub base: String,
    pub files: Vec<String>,
    /// Empty if the user removes the step.
    pub commit: Option<String>,
    pub pull: Option<PullDraft>,
    /// Sends the branch without a new pull request, because one is already open for it.
    #[serde(default)]
    pub push: bool,
    /// The parent repository that must point to the new commit.
    pub parent: Option<RepoId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullDraft {
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    pub id: DeliveryId,
    pub thread: ThreadId,
    pub steps: Vec<DeliveryStep>,
    pub at: Timestamp,
}

impl Delivery {
    pub fn is_open(&self) -> bool {
        self.steps.iter().any(|s| matches!(s.state, DeliveryState::Waiting | DeliveryState::Running))
            && !self.steps.iter().any(|s| matches!(s.state, DeliveryState::Failed { .. }))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeliveryStep {
    pub repo: RepoId,
    pub kind: DeliveryKind,
    pub state: DeliveryState,
    /// A commit, a branch or an address.
    pub detail: String,
    /// The reason of `DeliveryState::Failed` as a code with its data.
    #[serde(default)]
    pub failure: Option<DeliveryFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryFailure {
    EngineStopped,
    /// The engine stopped before this step.
    NotStarted,
    NoMessage,
    NothingToCommit,
    /// Git does not know the name or the email of the user.
    NoIdentity,
    /// A merge or a rebase is in progress.
    Busy {
        operation: String,
    },
    Hook {
        hook: String,
        output: String,
    },
    /// The remote has commits that the user does not have.
    Rejected {
        output: String,
    },
    Git {
        output: String,
    },
    /// The remote of the repository is not on the forge of the settings.
    NotOnForge,
    CheckFailed {
        name: String,
        detail: String,
    },
    ChecksLate {
        minutes: u32,
    },
    Other {
        code: RefusalCode,
        detail: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryKind {
    Commit,
    Push,
    Pull,
    Parent,
    Follow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Waiting,
    Running,
    Done,
    Failed { reason: String },
}
