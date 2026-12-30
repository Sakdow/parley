//! The folders of a repository on this computer: the one of the user and its worktrees.

use crate::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// One folder of a repository, and what is in it. The engine reads it from Git and never stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoCopy {
    /// Names the folder in the queries about files.
    pub id: RepoId,
    pub path: PathBuf,
    /// The folder of the user. Nothing removes it.
    pub main: bool,
    /// `None` for a folder that is on a commit without a branch.
    pub branch: Option<String>,
    /// The branch that a pull request goes to.
    pub base: Option<String>,
    /// The thread that works there.
    pub thread: Option<ThreadId>,
    /// The pull request that Claude reads there.
    pub review: Option<PullId>,
    /// The pull request that merged the branch.
    pub merged: Option<PullId>,
    /// The commits of the branch that `base` does not have, and the reverse.
    pub ahead: u32,
    pub behind: u32,
    /// The files that no commit has. They go with the folder.
    pub dirty: u32,
    /// No branch has the commit of the folder. It goes with the folder too.
    pub loose: bool,
    /// The change against `base`, with the files that no commit has.
    pub files: u32,
    pub added: u32,
    pub removed: u32,
    /// The app made the folder for a thread that is closed.
    pub left: bool,
}

impl RepoCopy {
    /// Nobody needs the folder any more, and its removal loses nothing.
    pub fn is_over(&self) -> bool {
        let used = self.main || self.thread.is_some() || self.review.is_some();
        !used && !self.loses() && (self.merged.is_some() || self.left)
    }

    /// The removal of the folder loses work.
    pub fn loses(&self) -> bool {
        self.dirty > 0 || self.loose
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    #[test]
    fn a_copy_is_over_when_nobody_needs_it_and_nothing_is_lost() {
        let left = RepoCopy { left: true, ..fixtures::copy("repo", "fix/a") };
        assert!(left.is_over());
        assert!(!RepoCopy { left: false, ..left.clone() }.is_over(), "a new one waits for its first work");
        assert!(RepoCopy { left: false, merged: Some("p".into()), ..left.clone() }.is_over());
        assert!(!RepoCopy { dirty: 1, ..left.clone() }.is_over());
        assert!(!RepoCopy { loose: true, ..left.clone() }.is_over());
        assert!(!RepoCopy { thread: Some("a".into()), ..left.clone() }.is_over());
        assert!(!RepoCopy { main: true, ..left }.is_over());
    }
}
