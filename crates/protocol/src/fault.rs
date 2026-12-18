use crate::{FaultId, RepoId, ThreadId, Timestamp, WorkspaceId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What a process of the app says about one of its own errors. It holds no text of the user: the
/// message, the spans and the trail come from the code, and a value is never in them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaultReport {
    /// Stable between two versions, for example `store.commit`. A panic has the code `panic`.
    pub code: String,
    pub message: String,
    pub crash: bool,
    pub process: Process,
    /// Relative to the source folder.
    pub file: String,
    pub line: u32,
    /// Version and commit.
    pub build: String,
    /// The operations that ran, from the outside to the inside.
    pub spans: Vec<String>,
    /// The names of the last commands, from the oldest.
    pub trail: Vec<String>,
    pub backtrace: Vec<String>,
    pub thread: Option<ThreadId>,
    /// A fault in a loop comes as one report with its number.
    pub count: u32,
    pub at: Timestamp,
}

impl FaultReport {
    /// Two reports with the same id are the same error. A line moves between two versions, so only a
    /// panic uses it.
    pub fn id(&self) -> FaultId {
        if self.crash {
            format!("{}@{}:{}", self.code, self.file, self.line).into()
        } else {
            format!("{}@{}", self.code, self.file).into()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Process {
    Window,
    Engine,
    Bridge,
}

/// One error of the app with all its reports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Fault {
    pub id: FaultId,
    pub last: FaultReport,
    pub count: u64,
    pub first_at: Timestamp,
    pub state: FaultState,
    pub cure: Option<Cure>,
    pub studied_at: Option<Timestamp>,
    /// The thread that corrects it.
    pub thread: Option<ThreadId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaultState {
    New,
    Studying,
    /// Claude read the code. `cure` is empty if it found no cause.
    Studied,
    Fixing,
    /// The user says that the error is corrected. It comes back if a newer version has it.
    Fixed,
    Ignored,
}

impl FaultState {
    /// The error still waits for a correction.
    pub fn is_open(self) -> bool {
        !matches!(self, Self::Fixed | Self::Ignored)
    }
}

/// The correction that Claude proposes. Nothing changes in the source before the user accepts it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cure {
    pub cause: String,
    pub change: String,
    /// Unified diff on the source folder.
    pub diff: String,
    /// The test that fails before the correction.
    pub test: String,
    pub sure: Sure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sure {
    Proven,
    Likely,
    Guess,
}

/// The session that watches the errors of the app and reads its source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Maintainer {
    pub on: bool,
    pub workspace: WorkspaceId,
    pub source: PathBuf,
    pub repo: Option<RepoId>,
    pub thread: Option<ThreadId>,
    /// The number of errors that Claude studies in one hour, so the limits of the user stay safe.
    pub per_hour: u32,
}
