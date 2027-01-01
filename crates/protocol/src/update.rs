use crate::Timestamp;
use serde::{Deserialize, Serialize};

/// The next version of the app: what the last look found, and where its install is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppUpdate {
    pub state: UpdateState,
    /// Why the last look or the last install failed, for the user. The next one that works clears it.
    pub failed: Option<String>,
    /// The last look that had an answer.
    pub looked_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum UpdateState {
    #[default]
    None,
    /// The automatic updates are off, so the version waits for the user.
    Offered {
        version: String,
    },
    Running {
        version: String,
        step: UpdateStep,
    },
    /// A restart opens it.
    Ready {
        version: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum UpdateStep {
    Downloading {
        /// The part that is here, from 0 to 100. Nothing before the first bytes, or when the server does not give the
        /// size.
        percent: Option<u8>,
    },
    /// The archive is here, and its sum is compared.
    Checking,
    Installing,
}
