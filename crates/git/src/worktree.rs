use crate::{
    Repo,
    error::{Error, Result},
    run::{check_rev, items, lossy},
    status,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// `None` if `HEAD` is on a commit and not on a branch.
    pub branch: Option<String>,
    pub head: Option<String>,
    /// The first folder of the clone. Nothing can remove it.
    pub main: bool,
    /// The folder does not exist any more.
    pub missing: bool,
}

impl Repo {
    /// Makes a folder under `under` with a new branch that starts at `start`, or at the last commit.
    ///
    /// The submodules of the new folder are empty, and the hooks do not run.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn add_worktree(&self, under: &Path, branch: &str, start: Option<&str>) -> Result<Worktree> {
        check_rev(branch)?;
        let path = under.join(format!("{}-{}", self.name(), branch.replace('/', "-")));
        fs::create_dir_all(under).map_err(Error::io("make the folder of the worktrees"))?;
        self.write("worktree")
            .args(["add", "--quiet", "--no-track", "-b", branch])
            .arg(&path)
            .arg(check_rev(start.unwrap_or("HEAD"))?)
            .done()?;
        let found = self.worktrees()?.into_iter().find(|tree| tree.branch.as_deref() == Some(branch));
        found.ok_or(Error::NotRepo { path })
    }

    /// Makes a folder under `under` on a branch that exists and that no other folder has.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn worktree_on(&self, under: &Path, branch: &str) -> Result<Worktree> {
        check_rev(branch)?;
        let path = under.join(format!("{}-{}", self.name(), branch.replace('/', "-")));
        fs::create_dir_all(under).map_err(Error::io("make the folder of the worktrees"))?;
        self.write("worktree").args(["add", "--quiet"]).arg(&path).arg(branch).done()?;
        let found = self.worktrees()?.into_iter().find(|tree| tree.branch.as_deref() == Some(branch));
        found.ok_or(Error::NotRepo { path })
    }

    /// Makes the worktree `path` again after its removal, on the branch that gave the folder its name. If another folder
    /// has this branch, the new branch `other` starts at its last commit. If the branch is gone, `other` starts at the
    /// last commit of the clone.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn worktree_again(&self, path: &Path, other: &str) -> Result<()> {
        self.write("worktree").args(["prune"]).done()?;
        let listed = self.read("for-each-ref").args(["--format=%(refname:lstrip=2)", "refs/heads"]).text()?;
        let is_named = |branch: &&str| path.ends_with(format!("{}-{}", self.name(), branch.replace('/', "-")));
        let branch = listed.lines().find(is_named);
        let is_held = self.worktrees()?.iter().any(|tree| tree.branch.is_some() && tree.branch.as_deref() == branch);
        let add = self.write("worktree").args(["add", "--quiet"]);
        match branch {
            Some(branch) if !is_held => add.arg(path).arg(branch).done(),
            _ => add.args(["--no-track", "-b", check_rev(other)?]).arg(path).arg(branch.unwrap_or("HEAD")).done(),
        }
    }

    /// Moves the branch of this folder to `commit`, if the commit is after its last one. A file that is not committed
    /// stays, and Git refuses the move if it overwrites this file.
    pub fn fast_forward(&self, commit: &str) -> Result<()> {
        self.write("merge").args(["--quiet", "--ff-only", check_rev(commit)?]).done()
    }

    /// Puts the folder `path` on `commit`, without a branch. A folder that is already a worktree of the clone moves to
    /// the commit. Git refuses the move if it overwrites a file that is not committed.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn detached_worktree(&self, path: &Path, commit: &str) -> Result<Worktree> {
        let commit = check_rev(commit)?;
        if self.worktrees()?.iter().any(|tree| same(&tree.path, path) && !tree.missing) {
            self.git.write(path, "checkout").args(["--quiet", "--detach", commit]).done()?;
        } else {
            self.write("worktree").args(["prune"]).done()?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(Error::io("make the folder of the worktrees"))?;
            }
            self.write("worktree").args(["add", "--quiet", "--detach"]).arg(path).arg(commit).done()?;
        }
        let found = self.worktrees()?.into_iter().find(|tree| same(&tree.path, path));
        found.ok_or_else(|| Error::NotRepo { path: path.to_path_buf() })
    }

    /// Links the worktrees at `paths` to this clone again, after the clone moved to another folder.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), worktrees = paths.len()))]
    pub fn repair_worktrees(&self, paths: &[PathBuf]) -> Result<()> {
        self.write("worktree").arg("repair").args(paths).done()
    }

    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn worktrees(&self) -> Result<Vec<Worktree>> {
        Ok(parse(&self.read("worktree").args(["list", "--porcelain", "-z"]).bytes()?))
    }

    /// Removes the folder and keeps the branch. Without `force`, it refuses if a file is not committed.
    /// An ignored file does not stop the removal.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), force))]
    pub fn remove_worktree(&self, path: &Path, force: bool) -> Result<()> {
        let exists = path.exists();
        if !exists && !self.worktrees()?.iter().any(|tree| tree.path == path) {
            return Ok(());
        }
        if exists && !force {
            let output = self.git.read(path, "status").args(status::FLAGS).arg("--ignore-submodules=none").bytes()?;
            let files: Vec<_> = status::parse(&output).entries.iter().map(|entry| lossy(entry.path)).collect();
            if !files.is_empty() {
                return Err(Error::Dirty { files });
            }
        }
        // Git refuses a worktree with submodules without this option, even if it is clean.
        let forced = force || path.join(".gitmodules").exists();
        self.write("worktree").arg("remove").args(forced.then_some("--force")).arg("--").arg(path).done()
    }
}

/// Git writes the real path of a folder, without its links.
fn same(known: &Path, path: &Path) -> bool {
    known == path || fs::canonicalize(path).is_ok_and(|real| real == known)
}

fn parse(output: &[u8]) -> Vec<Worktree> {
    let mut trees: Vec<Worktree> = Vec::new();
    for item in items(output) {
        let line = lossy(item);
        let (key, value) = line.split_once(' ').unwrap_or((&line, ""));
        if key == "worktree" {
            trees.push(Worktree { path: value.into(), main: trees.is_empty(), ..Worktree::default() });
        }
        let Some(tree) = trees.last_mut() else { continue };
        match key {
            "HEAD" => tree.head = (!value.bytes().all(|byte| byte == b'0')).then(|| value.into()),
            "branch" => tree.branch = Some(value.strip_prefix("refs/heads/").unwrap_or(value).into()),
            "prunable" => tree.missing = true,
            _ => {}
        }
    }
    trees
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_gives_the_state_of_each_folder() {
        let trees = parse(
            b"worktree /a b\0HEAD 12\0branch refs/heads/main\0\0worktree /c\0HEAD 13\0detached\0\0\
              worktree /d\0HEAD 14\0branch refs/heads/x/y\0prunable gitdir file points to nothing\0\0",
        );
        assert_eq!(trees.len(), 3);
        assert!(trees[0].main && trees[0].path == Path::new("/a b") && trees[0].branch.as_deref() == Some("main"));
        assert!(!trees[1].main && trees[1].branch.is_none() && !trees[1].missing);
        assert!(trees[2].missing && trees[2].branch.as_deref() == Some("x/y"));
        let empty = parse(b"worktree /a\0HEAD 0000\0branch refs/heads/main\0\0");
        assert_eq!(empty[0].head, None);
    }
}
