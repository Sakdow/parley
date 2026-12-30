//! All the Git work of the engine. Each call runs the `git` program and blocks until it ends.
//!
//! [`Git`] holds the environment of the program. It finds repositories with [`Git::discover`], reads one with
//! [`Git::open`] and gives a [`Repo`] for the rest: status, diffs, files, pull requests, worktrees and delivery.
//! [`Repo::checkpoints`] saves and restores the files around a turn. [`Git::merge3`] merges two versions of a text.
//!
//! No function writes to the index, the stash or the branches of the user, except [`Repo::commit`],
//! [`Repo::bump_submodule`], [`Repo::create_branch`], [`Repo::add_worktree`] and [`Repo::bring_base`].

mod blame;
mod checkpoint;
mod deliver;
mod diff;
mod discover;
mod error;
mod files;
mod identity;
pub mod limits;
mod merge;
mod natural;
mod objects;
pub mod patch;
mod pull;
mod run;
mod slug;
mod standing;
mod status;
mod temp_index;
mod tree;
mod worktree;

pub use checkpoint::{Checkpoints, FileChange, RestorePreview, SaveReport, Sizes, SkipReason, Skipped};
pub use discover::RepoInfo;
pub use error::{Error, Result};
pub use files::is_binary;
pub use merge::{Merge, THEIRS, YOURS};
pub use objects::Objects;
pub use pull::{FetchedPull, PullCommit};
pub use slug::parse as parse_slug;
pub use standing::{Change, Standing};
pub use worktree::Worktree;

use std::{
    ffi::OsString,
    fs,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

/// The `git` program and the variables that it gets on top of the environment of this process.
#[derive(Debug, Clone, Default)]
pub struct Git {
    env: Arc<Vec<(OsString, OsString)>>,
    fetches: Arc<pull::Fetches>,
}

impl Git {
    pub fn new() -> Self {
        Self::default()
    }

    /// The hooks get these variables too, for example the `PATH` of the login shell.
    pub fn with_env<K: Into<OsString>, V: Into<OsString>>(vars: impl IntoIterator<Item = (K, V)>) -> Self {
        let env = vars.into_iter().map(|(key, value)| (key.into(), value.into())).collect();
        Self { env: Arc::new(env), fetches: Arc::default() }
    }

    /// `root` is the top folder of a working tree. Nothing checks it here. [`Git::open`] does.
    pub fn repo(&self, root: impl Into<PathBuf>) -> Repo {
        Repo { git: self.clone(), root: root.into() }
    }
}

/// One working tree: a clone, a submodule or a linked worktree.
#[derive(Debug, Clone)]
pub struct Repo {
    git: Git,
    root: PathBuf,
}

impl Repo {
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn name(&self) -> String {
        folder_name(&self.root)
    }

    /// The folder with the index and `HEAD` of this working tree.
    fn git_dir(&self) -> Result<PathBuf> {
        git_dir(&self.root).ok_or_else(|| Error::NotRepo { path: self.root.clone() })
    }

    /// The folder with the objects and the references. All the worktrees of a clone share it.
    fn common_dir(&self) -> Result<PathBuf> {
        let dir = self.git_dir()?;
        Ok(match fs::read_to_string(dir.join("commondir")) {
            Ok(common) => dir.join(common.trim()),
            Err(_) => dir,
        })
    }

    /// The place of a path of the repository on the disk. It refuses a path that leaves the repository.
    fn inside(&self, path: &str) -> Result<PathBuf> {
        let safe = Path::new(path).components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
        let in_git = path.split('/').any(|part| part.eq_ignore_ascii_case(".git"));
        if safe && !in_git { Ok(self.root.join(path)) } else { Err(Error::InvalidPath { path: path.into() }) }
    }
}

pub fn folder_name(path: &Path) -> String {
    let Some(name) = path.file_name() else { return path.display().to_string() };
    let name = name.to_string_lossy();
    // A Go workspace names the folder after the address of the repository.
    name.strip_suffix(".git").filter(|name| !name.is_empty()).unwrap_or(&name).to_string()
}

/// Reads `.git` without a process. A submodule and a linked worktree have a file that points to the real folder.
fn git_dir(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    let dir = if fs::metadata(&dot).ok()?.is_dir() {
        dot
    } else {
        root.join(fs::read_to_string(&dot).ok()?.strip_prefix("gitdir:")?.trim())
    };
    dir.join("HEAD").is_file().then_some(dir)
}
