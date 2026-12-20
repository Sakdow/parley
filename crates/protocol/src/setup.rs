//! What the app needs on this computer, and whether the computer has it. The engine looks, and the windows show it.

use crate::RepoId;
use serde::{Deserialize, Serialize};

/// One need of the app and what the engine found for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupItem {
    pub need: Need,
    pub state: SetupState,
}

/// The name and the email that Git writes in a commit, without the spaces around. `None` when one is missing or the
/// email is not one.
pub fn commit_identity(name: &str, email: &str) -> Option<(String, String)> {
    let (name, email) = (name.trim(), email.trim());
    let fits = !name.is_empty() && email.contains('@') && !email.contains(char::is_whitespace);
    fits.then(|| (name.to_string(), email.to_string()))
}

impl SetupItem {
    pub fn is_ready(&self) -> bool {
        matches!(self.state, SetupState::Ready { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Need {
    Claude,
    Git,
    /// A workspace with at least one repository.
    Workspace,
    /// The name and the email of the commits of a delivery.
    Identity,
    /// The address of the forge and its token: reviews, pull requests and checks.
    Forge,
    /// The program that reads a language of the repositories: definitions, hovers and problems. `repo` is one
    /// repository that has the language.
    Language {
        language: String,
        repo: RepoId,
    },
}

impl Need {
    /// The app does nothing useful without it. It works without the others, with less.
    pub fn is_required(&self) -> bool {
        matches!(self, Self::Claude | Self::Git | Self::Workspace)
    }

    /// The name in `Settings.setup_later`.
    pub fn key(&self) -> String {
        match self {
            Self::Claude => "claude".into(),
            Self::Git => "git".into(),
            Self::Workspace => "workspace".into(),
            Self::Identity => "identity".into(),
            Self::Forge => "forge".into(),
            Self::Language { language, .. } => format!("language.{}", language.to_lowercase()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum SetupState {
    /// `found` is what the engine found: a version, a name or an address. It can be empty.
    Ready {
        found: String,
    },
    Missing,
    /// It is there and it does not work, for example a token that the forge refuses.
    Broken {
        reason: String,
    },
    /// A program that the app installs itself if `private`. If not, the user runs the command.
    Installable {
        tool: String,
        command: String,
        megabytes: u32,
        private: bool,
    },
}
