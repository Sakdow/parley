use std::path::{Path, PathBuf};

/// Where Git keeps the state of a repository. The two folders differ for a linked worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GitDir {
    /// Has `HEAD` and the index.
    pub own: PathBuf,
    /// Has the branches and `info/exclude`.
    pub common: PathBuf,
}

impl GitDir {
    pub fn find(root: &Path) -> Option<Self> {
        let entry = root.join(".git");
        let own = if entry.is_dir() {
            entry
        } else {
            let link = std::fs::read_to_string(&entry).ok()?;
            tidy(&root.join(link.strip_prefix("gitdir:")?.trim()))
        };
        let common = match std::fs::read_to_string(own.join("commondir")) {
            Ok(link) => tidy(&own.join(link.trim())),
            Err(_) => own.clone(),
        };
        Some(Self { own, common })
    }
}

/// Removes the `..` of a link of Git, so the path is a prefix of the paths that the watcher gives.
fn tidy(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_repository_submodule_and_worktree() {
        let temp = tempfile::tempdir().unwrap();
        let top = temp.path().canonicalize().unwrap();
        for folder in ["main/.git/modules/sub", "main/sub", "main/.git/worktrees/side", "side", "nothing"] {
            std::fs::create_dir_all(top.join(folder)).unwrap();
        }
        std::fs::write(top.join("main/sub/.git"), "gitdir: ../.git/modules/sub\n").unwrap();
        std::fs::write(top.join("side/.git"), format!("gitdir: {}/main/.git/worktrees/side\n", top.display())).unwrap();
        std::fs::write(top.join("main/.git/worktrees/side/commondir"), "../..\n").unwrap();

        let find = |root: &str| GitDir::find(&top.join(root)).map(|git| (git.own, git.common));
        let path = |path: &str| top.join(path);
        assert_eq!(find("main"), Some((path("main/.git"), path("main/.git"))));
        assert_eq!(find("main/sub"), Some((path("main/.git/modules/sub"), path("main/.git/modules/sub"))));
        assert_eq!(find("side"), Some((path("main/.git/worktrees/side"), path("main/.git"))));
        assert_eq!(find("nothing"), None);
    }
}
