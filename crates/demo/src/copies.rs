//! The folders of the repositories of the demo: the one of the user, and the worktrees.

use crate::{
    Demo,
    answers::{CHANGES, COMMITTED, PULL},
    diff,
};
use core_logic::Input;
use protocol::{wire::FromEngine, *};
use std::path::PathBuf;

const README: &str = include_str!("../assets/readme.diff");
const STACK: &str = include_str!("../assets/stack.diff");
/// The place that a worktree takes on the disk.
const BYTES: u64 = 412 * 1024 * 1024;

fn base(repo: &str, branch: &str) -> RepoCopy {
    let repo = RepoId::from(repo);
    RepoCopy {
        path: format!("/home/you/dev/{}", repo.as_str().trim_start_matches("repo_")).into(),
        id: repo,
        main: true,
        branch: Some(branch.into()),
        base: Some("main".into()),
        thread: None,
        review: None,
        merged: None,
        ahead: 0,
        behind: 0,
        dirty: 0,
        loose: false,
        files: 0,
        added: 0,
        removed: 0,
        left: false,
    }
}

fn tree(repo: &str, folder: &str, branch: &str) -> RepoCopy {
    let path = PathBuf::from(format!("/home/you/dev/.worktrees/{folder}"));
    RepoCopy { id: RepoId::from(repo).in_folder(&path), path, main: false, ..base(repo, branch) }
}

pub fn fill() -> Vec<RepoCopy> {
    let readme = tree("repo_nodes", "readme", "docs/node-readme");
    let thread = ThreadId::from("th_readme");
    let review = tree("repo_pages", "pages-pr-7", "");
    let copies = vec![
        base("repo_nodes", "feat/whole-page"),
        RepoCopy { id: RepoId::from("repo_nodes").in_worktree(&thread), thread: Some(thread), ahead: 1, ..readme },
        RepoCopy { left: true, ahead: 1, behind: 4, ..tree("repo_nodes", "empty-page", "fix/empty-page") },
        base("repo_pages", "main"),
        RepoCopy { branch: None, review: Some("pr_7".into()), ahead: 3, ..review },
        tree("repo_pages", "try-1", "try/1"),
        base("repo_stack", "main"),
        RepoCopy { ahead: 2, behind: 31, ..tree("repo_stack", "stack-update", "chore/stack-update") },
    ];
    copies.into_iter().map(measured).collect()
}

/// The size of a copy agrees with the change that the page shows.
fn measured(mut copy: RepoCopy) -> RepoCopy {
    let count = |number: usize| u32::try_from(number).unwrap_or(u32::MAX);
    let files = files_of(&copy, true);
    copy.dirty = count(files_of(&copy, false).len());
    copy.files = count(files.len());
    copy.added = files.iter().map(|file| file.added).sum();
    copy.removed = files.iter().map(|file| file.removed).sum();
    copy
}

fn files_of(copy: &RepoCopy, all: bool) -> Vec<FileDiff> {
    let (loose, committed) = match (copy.id.base().as_str(), copy.branch.as_deref()) {
        ("repo_nodes", Some("feat/whole-page")) => (CHANGES, COMMITTED),
        ("repo_nodes", Some("docs/node-readme")) => (README, COMMITTED),
        ("repo_nodes", Some("fix/empty-page")) => ("", COMMITTED),
        ("repo_pages", None) => ("", PULL),
        ("repo_stack", Some("chore/stack-update")) => ("", STACK),
        _ => ("", ""),
    };
    let mut files = diff::parse(loose);
    if all {
        files.extend(diff::parse(committed));
    }
    files
}

fn gone() -> Refusal {
    Refusal::new(RefusalCode::NotFound, "this worktree is not there any more")
}

impl Demo {
    pub(crate) fn copies_of(&self, workspace: &WorkspaceId) -> Vec<RepoCopy> {
        let Some(workspace) = self.state.workspaces.get(workspace) else { return Vec::new() };
        let repos = workspace.repos.iter();
        repos.flat_map(|repo| self.copies.iter().filter(move |copy| copy.id.base() == *repo)).cloned().collect()
    }

    pub(crate) fn copy_changes(&self, id: &RepoId, all: bool) -> Result<Vec<RepoChanges>, Refusal> {
        let copy = self.copies.iter().find(|copy| copy.id == *id).ok_or_else(gone)?;
        let files = files_of(copy, all);
        let by_claude = if copy.thread.is_some() { vec!["README.md".to_string()] } else { Vec::new() };
        Ok(vec![RepoChanges { repo: id.clone(), branch: copy.branch.clone(), files, by_claude }])
    }

    pub(crate) fn copy_size(&self, id: &RepoId) -> Result<u64, Refusal> {
        let index = self.copies.iter().position(|copy| copy.id == *id).ok_or_else(gone)?;
        Ok(BYTES + index as u64 * 61 * 1024 * 1024)
    }

    pub(crate) fn change_copies(&mut self, command: &Command) -> Option<(Vec<FromEngine>, Result<(), Refusal>)> {
        let (repo, result) = match command {
            Command::AddCopy { repo, branch } => (repo, self.add_copy(repo, branch.as_ref()).map(|()| None)),
            Command::RemoveCopy { copy, lose } => (copy, self.remove_copy(copy, *lose)),
            Command::UpdateCopy { copy } => (copy, self.update_copy(copy).map(|()| None)),
            _ => return None,
        };
        let thread = match result {
            Ok(thread) => thread,
            Err(refusal) => return Some((Vec::new(), Err(refusal))),
        };
        let archive = thread.map(|thread| self.decide(Input::Command(Command::Archive { thread })).0);
        let mut frames = archive.unwrap_or_default();
        frames.push(FromEngine::Live(Live::CopiesChanged { repo: repo.base() }));
        Some((frames, Ok(())))
    }

    fn add_copy(&mut self, repo: &RepoId, branch: Option<&String>) -> Result<(), Refusal> {
        let taken = |name: &String| self.copies.iter().any(|copy| copy.branch.as_ref() == Some(name));
        let name = branch.cloned().or_else(|| (1..).map(|number| format!("try/{number}")).find(|name| !taken(name)));
        let name = name.unwrap_or_default();
        let last = self.copies.iter().rposition(|copy| copy.id.base() == repo.base()).ok_or_else(gone)?;
        let copy = tree(repo.base().as_str(), &name.replace('/', "-"), &name);
        self.copies.insert(last + 1, measured(copy));
        Ok(())
    }

    fn remove_copy(&mut self, id: &RepoId, lose: bool) -> Result<Option<ThreadId>, Refusal> {
        let place = self.copies.iter().enumerate().find(|(_, copy)| copy.id == *id);
        let (index, copy) = place.ok_or_else(gone)?;
        if copy.main {
            return Err(Refusal::new(RefusalCode::Invalid, "this is your main copy"));
        }
        if copy.loses() && !lose {
            return Err(Refusal::new(RefusalCode::WrongState, "it has work that no branch has"));
        }
        Ok(self.copies.remove(index).thread)
    }

    fn update_copy(&mut self, id: &RepoId) -> Result<(), Refusal> {
        let copy = self.copies.iter_mut().find(|copy| copy.id == *id).ok_or_else(gone)?;
        copy.behind = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_with_work_goes_only_when_the_user_accepts_the_loss() {
        let mut demo = Demo::new();
        let readme = RepoId::from("repo_nodes").in_worktree(&"th_readme".into());
        assert_eq!(demo.remove_copy(&readme, false).unwrap_err().code, RefusalCode::WrongState);
        assert_eq!(demo.remove_copy(&readme, true), Ok(Some("th_readme".into())));
        assert_eq!(demo.copy_changes(&readme, true).unwrap_err().code, RefusalCode::NotFound);
    }

    #[test]
    fn a_new_worktree_takes_the_first_free_name() {
        let mut demo = Demo::new();
        demo.add_copy(&"repo_pages".into(), None).unwrap();
        let names: Vec<_> = demo.copies.iter().filter_map(|copy| copy.branch.as_deref()).collect();
        assert!(names.contains(&"try/2"), "{names:?}");
    }
}
