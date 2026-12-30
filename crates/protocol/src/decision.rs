//! The questions that wait for the user, and the answers.

use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    /// The answers that the user changed since, the first one first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<PastAnswer>,
    /// The new answer of the user. Claude does not have it yet, so the user can take it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<NextAnswer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PastAnswer {
    pub answer: Answer,
    pub at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NextAnswer {
    pub answer: Answer,
    /// When Claude gets it.
    pub at: Timestamp,
}

impl Decision {
    pub fn is_open(&self) -> bool {
        self.answer.is_none() && !self.expired
    }

    /// Something can still happen to it, so the engine keeps it in memory.
    pub fn is_live(&self) -> bool {
        self.is_open() || self.next.is_some()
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
    /// Claude asks to remove one of its points of a review, because it no longer holds.
    Withdraw {
        pull: PullId,
        point: MessageId,
        title: String,
        reason: String,
    },
    /// Claude asks to put its new text in one of its points, which the user changed.
    Rewrite {
        pull: PullId,
        point: MessageId,
        kind: MessageKind,
        title: String,
        text: String,
        reason: String,
    },
}

/// What Claude reads when the user skips its question.
pub const NO_ANSWER: &str = "The user does not answer this question. Use your judgment.";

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
