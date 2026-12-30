//! The folders of the repositories: what is in each one, and what the user does with a worktree.

use crate::{Engine, Shared, blocking, checkpoints, failed, not_found, repos};
use protocol::*;
use std::{
    collections::{BTreeMap, HashSet},
    os::unix::fs::MetadataExt as _,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

/// Git reads this number of folders at the same time.
const READERS: usize = 6;
/// The branches of the worktrees that the user makes: `try/1`, `try/2`.
const TRY: &str = "try/";

/// The worktrees where no thread works. The query on a file names one with its folder, and the engine reads only the
/// folders that Git gave.
#[derive(Default)]
pub struct Copies {
    known: Mutex<HashSet<PathBuf>>,
    /// Those that a window reads. The engine follows their files.
    read: Mutex<BTreeMap<RepoId, PathBuf>>,
    /// One worktree comes or goes at a time.
    pub gate: tokio::sync::Mutex<()>,
}

impl Copies {
    fn known(&self) -> MutexGuard<'_, HashSet<PathBuf>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> MutexGuard<'_, BTreeMap<RepoId, PathBuf>> {
        self.read.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn has(&self, folder: &Path) -> bool {
        self.known().contains(folder)
    }

    pub fn followed(&self) -> BTreeMap<RepoId, PathBuf> {
        self.read().clone()
    }

    fn forget(&self, folder: &Path) {
        self.known().remove(folder);
        self.read().retain(|_, path| path != folder);
    }
}

/// What the app knows of a worktree before Git reads it.
#[derive(Default)]
struct Use {
    thread: Option<ThreadId>,
    review: Option<PullId>,
    merged: Option<PullId>,
    left: bool,
}

fn use_of(state: &core_logic::State, repo: &Repo, tree: &git::Worktree) -> Use {
    let mut found = Use::default();
    let here = |thread: &&Thread| thread.folder_of(&repo.id) == Some(&tree.path);
    let threads = state.threads.values().filter(|thread| thread.kind == ThreadKind::Work).filter(here);
    match threads.max_by_key(|thread| (!thread.archived, thread.updated_at)) {
        Some(thread) if thread.archived => found.left = true,
        Some(thread) => found.thread = Some(thread.id.clone()),
        None => {}
    }
    let name = tree.path.file_name().map(|name| name.to_string_lossy()).unwrap_or_default();
    for pull in state.pulls.values().filter(|pull| pull.repo.as_ref() == Some(&repo.id)) {
        if tree.branch.is_none() && name == review_name(repo, pull) {
            match pull.state {
                PullState::Open => found.review = Some(pull.id.clone()),
                PullState::Merged => found.merged = Some(pull.id.clone()),
                _ => found.left = true,
            }
        }
        if pull.state == PullState::Merged && tree.branch.as_ref() == Some(&pull.head.branch) {
            found.merged = Some(pull.id.clone());
        }
    }
    found
}

/// The name of the folder where Claude reads a pull request.
pub fn review_name(repo: &Repo, pull: &Pull) -> String {
    format!("{}-pr-{}", repo.name, pull.number)
}

/// The folders of the repositories of a workspace, the one of the user first.
pub async fn list(engine: &Shared, workspace: &WorkspaceId) -> Result<Vec<RepoCopy>, Refusal> {
    let repos: Vec<Repo> = {
        let state = engine.state();
        let workspace = state.workspaces.get(workspace).ok_or_else(|| not_found("this workspace does not exist"))?;
        workspace.repos.iter().filter_map(|id| state.repos.get(id)).cloned().collect()
    };
    let shared = engine.clone();
    let copies = blocking(move || {
        let trees: Vec<(Repo, git::Worktree)> = repos
            .into_iter()
            .flat_map(|repo| {
                let trees = shared.git.repo(&repo.path).worktrees().unwrap_or_else(|error| {
                    tracing::warn!(%error, "the worktrees of a repository are not readable");
                    Vec::new()
                });
                trees.into_iter().filter(|tree| !tree.missing).map(move |tree| (repo.clone(), tree))
            })
            .collect();
        let read = |(repo, tree): &(Repo, git::Worktree)| copy(&shared, repo, tree);
        let mut copies = Vec::with_capacity(trees.len());
        for some in trees.chunks(READERS) {
            std::thread::scope(|scope| {
                let reading: Vec<_> = some.iter().map(|tree| scope.spawn(move || read(tree))).collect();
                copies.extend(reading.into_iter().filter_map(|read| read.join().ok().flatten()));
            });
        }
        copies
    })
    .await;
    let folders = copies.iter().filter_map(|copy| copy.id.folder().map(Path::to_path_buf));
    engine.copies.known().extend(folders);
    Ok(copies)
}

fn copy(engine: &Shared, repo: &Repo, tree: &git::Worktree) -> Option<RepoCopy> {
    // The clone of a submodule has its folder inside the one of its parent.
    let path = if tree.main { repo.path.clone() } else { tree.path.clone() };
    let used = if tree.main { Use::default() } else { use_of(&engine.state(), repo, tree) };
    let standing = match engine.git.repo(&path).standing() {
        Ok(standing) => standing,
        Err(error) => {
            tracing::warn!(%error, "a worktree is not readable");
            return None;
        }
    };
    let id = match &used.thread {
        _ if tree.main => repo.id.clone(),
        Some(thread) => repo.id.in_worktree(thread),
        None => repo.id.in_folder(&path),
    };
    Some(RepoCopy {
        id,
        path,
        main: tree.main,
        branch: standing.branch,
        base: standing.base,
        thread: used.thread,
        review: used.review,
        merged: used.merged,
        ahead: standing.ahead,
        behind: standing.behind,
        dirty: standing.dirty,
        loose: standing.loose,
        files: standing.size.files,
        added: standing.size.added,
        removed: standing.size.removed,
        left: used.left,
    })
}

/// What is not committed in one folder. With `all`, the commits of its branch too.
pub async fn changes(engine: &Shared, id: &RepoId, all: bool) -> Result<Vec<RepoChanges>, Refusal> {
    let place = engine.place(id)?;
    if id.folder().is_some() && engine.copies.read().insert(id.clone(), place.path.clone()).is_none() {
        let engine = engine.clone();
        tokio::spawn(async move { repos::sync(&engine).await });
    }
    let (git, repo) = (engine.git.clone(), id.clone());
    let changes = blocking(move || {
        let folder = git.repo(&place.path);
        let branch = folder.status()?.branch;
        let start = if all { folder.branch_start()? } else { None };
        let files = folder.working_diff(start.as_deref(), None)?;
        Ok(vec![RepoChanges { repo, branch, files, by_claude: Vec::new() }])
    });
    let changes = changes.await.map_err(|error: git::Error| failed(error))?;
    Ok(match id.worktree() {
        Some(thread) => checkpoints::mark_claude(engine, &thread, changes),
        None => changes,
    })
}

/// The place that a folder takes on the disk. It does not follow the links.
pub async fn size(engine: &Shared, id: &RepoId) -> Result<u64, Refusal> {
    let place = engine.place(id)?;
    Ok(blocking(move || {
        let _span = tracing::info_span!("copies.size").entered();
        let (mut bytes, mut left) = (0, vec![place.path]);
        while let Some(folder) = left.pop() {
            let Ok(entries) = std::fs::read_dir(folder) else { continue };
            for entry in entries.flatten() {
                let Ok(meta) = entry.metadata() else { continue };
                bytes += meta.blocks() * 512;
                if meta.is_dir() {
                    left.push(entry.path());
                }
            }
        }
        bytes
    })
    .await)
}

pub async fn add(engine: &Shared, repo: &RepoId, branch: Option<String>) -> Result<(), Refusal> {
    let repo = engine.repo(&repo.base())?;
    let _gate = engine.copies.gate.lock().await;
    let under = engine.options.folder.join("worktrees").join(repo.id.as_str());
    let (git, id) = (engine.git.clone(), repo.id.clone());
    blocking(move || {
        let clone = git.repo(&repo.path);
        match branch {
            Some(branch) => clone.worktree_on(&under, &branch),
            None => {
                let mut number = 1;
                while clone.has_branch(&format!("{TRY}{number}"))? {
                    number += 1;
                }
                clone.add_worktree(&under, &format!("{TRY}{number}"), clone.base_rev()?.as_deref())
            }
        }
    })
    .await
    .map_err(failed)?;
    engine.live(Live::CopiesChanged { repo: id });
    Ok(())
}

pub async fn remove(engine: &Shared, id: &RepoId, lose: bool) -> Result<(), Refusal> {
    let place = engine.place(id)?;
    let clone = engine.repo(&id.base())?;
    if place.path == clone.path {
        return Err(Refusal::new(RefusalCode::Invalid, "this is your main copy"));
    }
    if !lose {
        is_free(engine, &place.path).await?;
    }
    let _gate = engine.copies.gate.lock().await;
    let threads: Vec<Thread> = {
        let state = engine.state();
        let is_there = |thread: &&Thread| {
            thread.cwd.as_ref() == Some(&place.path) || thread.folders.values().any(|folder| *folder == place.path)
        };
        state.threads.values().filter(is_there).cloned().collect()
    };
    for thread in threads {
        if thread.kind == ThreadKind::Work && !thread.archived {
            engine.brain.commanded(Command::Archive { thread: thread.id.clone() }).await?;
        }
        engine.sessions.forget(engine, &thread.id).await;
    }
    // Claude can write until its session ends.
    if !lose {
        is_free(engine, &place.path).await?;
    }
    let (git, path) = (engine.git.clone(), place.path.clone());
    let removed = blocking(move || git.repo(&clone.path).remove_worktree(&path, lose)).await;
    removed.map_err(|error| if matches!(error, git::Error::Dirty { .. }) { has_work() } else { failed(error) })?;
    engine.copies.forget(&place.path);
    repos::sync(engine).await;
    engine.live(Live::CopiesChanged { repo: id.base() });
    Ok(())
}

fn has_work() -> Refusal {
    Refusal::new(RefusalCode::WrongState, "it has work that no branch has")
}

async fn is_free(engine: &Shared, folder: &Path) -> Result<(), Refusal> {
    let (git, folder) = (engine.git.clone(), folder.to_path_buf());
    let standing = blocking(move || git.repo(folder).standing()).await.map_err(failed)?;
    if standing.dirty > 0 || standing.loose { Err(has_work()) } else { Ok(()) }
}

pub async fn update(engine: &Shared, id: &RepoId) -> Result<(), Refusal> {
    let place = engine.place(id)?;
    if id.worktree().is_some_and(|thread| engine.running_turn(&thread).is_some()) {
        return Err(Refusal::new(RefusalCode::WrongState, "Claude works there. Wait for the end of the turn"));
    }
    let git = engine.git.clone();
    blocking(move || git.repo(&place.path).bring_base()).await.map_err(|error| match error {
        git::Error::Conflicts { .. } => Refusal::new(RefusalCode::WrongState, error.to_string()),
        error => failed(error),
    })?;
    engine.live(Live::FilesChanged { repo: id.clone(), paths: Vec::new() });
    engine.live(Live::CopiesChanged { repo: id.base() });
    Ok(())
}

/// The folder that a query names, if it is a worktree without a thread.
pub fn place(engine: &Engine, repo: &Repo, id: &RepoId) -> Option<Result<Repo, Refusal>> {
    let folder = id.folder()?;
    Some(match engine.copies.has(folder) {
        true => Ok(Repo { id: id.clone(), path: folder.to_path_buf(), ..repo.clone() }),
        false => Err(not_found("this worktree is not there any more")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    #[test]
    fn a_worktree_belongs_to_its_thread_or_to_its_pull_request() {
        let mut state = core_logic::State::default();
        let repo = fixtures::repo("nodes", "/code/nodes");
        state.apply(&Change::Repo(repo.clone()));
        let tree = |path: &str, branch: Option<&str>| git::Worktree {
            path: path.into(),
            branch: branch.map(String::from),
            ..git::Worktree::default()
        };
        let subjects = vec![Subject::Repo { repo: repo.id.clone() }];
        let thread = Thread { cwd: Some("/trees/one".into()), subjects, ..fixtures::thread("a") };
        state.apply(&Change::Thread(thread.clone()));
        assert_eq!(use_of(&state, &repo, &tree("/trees/one", Some("fix/one"))).thread, Some(thread.id.clone()));
        assert_eq!(use_of(&state, &repo, &tree("/trees/two", Some("fix/two"))).thread, None);

        state.apply(&Change::Thread(Thread { archived: true, ..thread }));
        let used = use_of(&state, &repo, &tree("/trees/one", Some("fix/one")));
        assert!(used.left && used.thread.is_none(), "its thread is closed");

        let mut pull = Pull { repo: Some(repo.id.clone()), number: 7, ..fixtures::pull("p") };
        pull.head.branch = "fix/two".into();
        state.apply(&Change::Pull(Box::new(pull.clone())));
        assert_eq!(use_of(&state, &repo, &tree("/trees/nodes-pr-7", None)).review, Some(pull.id.clone()));
        pull.state = PullState::Merged;
        state.apply(&Change::Pull(Box::new(pull.clone())));
        assert_eq!(use_of(&state, &repo, &tree("/trees/two", Some("fix/two"))).merged, Some(pull.id.clone()));
        assert_eq!(use_of(&state, &repo, &tree("/trees/nodes-pr-7", None)).merged, Some(pull.id));
    }
}
