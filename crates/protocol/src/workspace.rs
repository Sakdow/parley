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
