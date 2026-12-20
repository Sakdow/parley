use crate::{RepoId, Timestamp, WorkspaceId};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// A named set of repositories. A window shows one workspace.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: WorkspaceId,
    pub name: String,
    pub repos: Vec<RepoId>,
    pub opened_at: Timestamp,
    #[serde(default)]
    pub look: WorkspaceLook,
}

/// How a window shows its workspace, so the user knows where they are at a glance. Each part that the user did not
/// choose comes from the name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceLook {
    /// One of the five hues of the marks, from 0.
    pub hue: Option<u8>,
    pub art: Option<Art>,
    /// Another emblem from the same name. 0 is the emblem of the name.
    pub emblem: u32,
    /// A thin line in the hue along the top of the window.
    pub top_line: bool,
}

impl Default for WorkspaceLook {
    fn default() -> Self {
        Self { hue: None, art: None, emblem: 0, top_line: true }
    }
}

/// The drawing behind the name of the workspace, in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Art {
    None,
    Waves,
    Contours,
    Dots,
}

impl Art {
    pub const ALL: [Self; 4] = [Self::None, Self::Waves, Self::Contours, Self::Dots];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Repo {
    pub id: RepoId,
    pub name: String,
    pub path: PathBuf,
    /// `owner/name` on the forge, read from the `origin` remote.
    pub slug: Option<String>,
    /// The repository that holds this one as a submodule.
    pub parent: Option<RepoId>,
    /// The first commit. It stays when the folder moves, so the app finds the repository again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
}

/// Where a repository stands now. The engine reads it from Git and never stores it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RepoStatus {
    pub branch: Option<String>,
    pub default_branch: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: u32,
}
