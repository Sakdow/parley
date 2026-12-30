//! The folders that the app follows: the repositories of the workspaces and the worktrees of the threads. A change on the
//! disk updates the list of files, the language servers, the status and the windows.

use crate::{Engine, Shared, blocking, failed, forge, prompt};
use context::Tree;
use prompts::Values;
use protocol::*;
use search::{Cancel, Event, FileIndex, Watcher};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// Many events can come together, for example during a build.
const SETTLE: Duration = Duration::from_millis(120);
/// The folders that a moved repository proposes. More would only be copies of the same clone.
const MOVED_CANDIDATES: usize = 4;

pub struct Repos {
    watcher: Option<Watcher>,
    events: UnboundedSender<Event>,
    receiver: Mutex<Option<UnboundedReceiver<Event>>>,
    followed: Mutex<HashMap<RepoId, Followed>>,
    search: Mutex<Cancel>,
    names: Mutex<Cancel>,
    opening: tokio::sync::Mutex<()>,
    /// The threads that asked for a folder and did not get it. Their messages must not run in the folder of the user.
    without_folder: Mutex<HashMap<(ThreadId, RepoId), Refusal>>,
}

#[derive(Clone)]
struct Followed {
    path: PathBuf,
    /// Empty until the first search.
    index: Arc<RwLock<Option<FileIndex>>>,
    status: Arc<Mutex<Option<RepoStatus>>>,
    tree: Arc<Mutex<KeptTree>>,
}

/// The context tree of a repository. Each change on the disk gives a new generation, so a walk that started before the
/// change does not stay.
#[derive(Default)]
struct KeptTree {
    generation: u64,
    kept: Option<(Instant, u64, Arc<Tree>)>,
}

impl KeptTree {
    fn changed(&mut self) {
        self.generation += 1;
        self.kept = None;
    }
}

impl Repos {
    pub fn new() -> Self {
        let (events, receiver) = unbounded_channel();
        let sender = events.clone();
        let watcher = Watcher::new(move |event| drop(sender.send(event)));
        let watcher = watcher
            .inspect_err(|error| tracing::error!(code = "repos.watch", %error, "The app cannot follow the files"))
            .ok();
        Self {
            watcher,
            events,
            receiver: Mutex::new(Some(receiver)),
            followed: Mutex::default(),
            search: Mutex::default(),
            names: Mutex::default(),
            opening: tokio::sync::Mutex::default(),
            without_folder: Mutex::default(),
        }
    }

    fn without_folder(&self) -> MutexGuard<'_, HashMap<(ThreadId, RepoId), Refusal>> {
        self.without_folder.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn refused_folder(&self, thread: &ThreadId, repo: &RepoId, refusal: &Refusal) {
        let detail = format!("Claude has no folder to work in. {}", refusal.detail);
        self.without_folder().insert((thread.clone(), repo.clone()), Refusal::new(refusal.code, detail));
    }

    /// Why the thread has no folder. The next turn asks for the folder again.
    pub fn has_folders(&self, thread: &Thread) -> Result<(), Refusal> {
        let refused = self.without_folder();
        let mut missing = thread.repos().filter(|repo| thread.folder_of(repo).is_none());
        missing.find_map(|repo| refused.get(&(thread.id.clone(), repo.clone())).cloned()).map_or(Ok(()), Err)
    }

    fn followed(&self) -> MutexGuard<'_, HashMap<RepoId, Followed>> {
        self.followed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, repo: &RepoId) -> Option<Followed> {
        self.followed().get(repo).cloned()
    }

    /// Keeps the new search and gives the one before it.
    pub fn next_search(&self, search: Cancel) -> Cancel {
        std::mem::replace(&mut self.search.lock().unwrap_or_else(PoisonError::into_inner), search)
    }

    /// The same for the names. The two searches of one text run at the same time.
    pub fn next_names(&self, search: Cancel) -> Cancel {
        std::mem::replace(&mut self.names.lock().unwrap_or_else(PoisonError::into_inner), search)
    }

    /// The folders and the files of `path`. A followed repository keeps them until a change or for `age`.
    pub fn tree(&self, id: &RepoId, path: &Path, age: Duration) -> Arc<Tree> {
        let Some(known) = self.get(id).filter(|known| known.path == path) else {
            return Arc::new(Tree::read(path, ""));
        };
        let generation = {
            let kept = known.tree.lock().unwrap_or_else(PoisonError::into_inner);
            match &kept.kept {
                Some((at, generation, tree)) if *generation == kept.generation && at.elapsed() < age => {
                    return tree.clone();
                }
                _ => kept.generation,
            }
        };
        let tree = Arc::new(Tree::read(path, ""));
        let mut kept = known.tree.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.generation == generation {
            kept.kept = Some((Instant::now(), generation, tree.clone()));
        }
        tree
    }

    /// Tells that a file changed without the delay of the watcher.
    pub fn touched(&self, repo: &RepoId, paths: Vec<String>) {
        let _ = self.events.send(Event { repo: repo.clone(), paths, git: false });
    }
}

/// The folders to follow now.
fn wanted(engine: &Engine) -> BTreeMap<RepoId, PathBuf> {
    let state = engine.state();
    let used = state.workspaces.values().flat_map(|workspace| &workspace.repos);
    let mut wanted: BTreeMap<RepoId, PathBuf> =
        used.filter_map(|id| state.repos.get(id)).map(|repo| (repo.id.clone(), repo.path.clone())).collect();
    for thread in state.threads.values().filter(|thread| !thread.archived) {
        for repo in thread.repos().filter_map(|id| state.repos.get(id)) {
            let place = thread.place_of(repo);
            if let (Some(_), Some(folder)) = (place.worktree(), thread.folder_of(&repo.id)) {
                wanted.insert(place, folder.clone());
            }
        }
    }
    wanted.extend(engine.copies.followed());
    wanted
}

/// Follows the new folders and leaves the others.
pub async fn sync(engine: &Shared) {
    let wanted = wanted(engine);
    let (mut added, mut removed) = (Vec::new(), Vec::new());
    {
        let mut followed = engine.repos.followed();
        followed.retain(|id, known| {
            let keep = wanted.get(id) == Some(&known.path);
            if !keep {
                removed.push((id.clone(), known.path.clone()));
            }
            keep
        });
        for (id, path) in wanted {
            if !followed.contains_key(&id) {
                let known = Followed {
                    path: path.clone(),
                    index: Arc::default(),
                    status: Arc::default(),
                    tree: Arc::default(),
                };
                followed.insert(id.clone(), known);
                added.push((id, path));
            }
        }
    }
    for (id, path) in removed {
        if let Some(watcher) = &engine.repos.watcher {
            watcher.remove(&id);
        }
        engine.code.leave(&id, &path).await;
    }
    if added.is_empty() {
        return;
    }
    let engine = engine.clone();
    blocking(move || {
        for (id, path) in added {
            if let Some(watcher) = &engine.repos.watcher
                && let Err(error) = watcher.add(id.clone(), &path)
            {
                tracing::warn!(%error, "a repository is not followed");
            }
            read_status(&engine, &id);
        }
    })
    .await;
}

/// Reads the events until the engine stops.
pub async fn run(engine: Shared) {
    let receiver = engine.repos.receiver.lock().unwrap_or_else(PoisonError::into_inner).take();
    let Some(mut events) = receiver else { return };
    while let Some(first) = events.recv().await {
        tokio::time::sleep(SETTLE).await;
        let mut changed: HashMap<RepoId, (HashSet<String>, bool)> = HashMap::new();
        let mut keep = |event: Event| {
            let entry = changed.entry(event.repo).or_default();
            entry.0.extend(event.paths);
            entry.1 |= event.git;
        };
        keep(first);
        while let Ok(event) = events.try_recv() {
            keep(event);
        }
        for (repo, (paths, _)) in changed {
            let Some(known) = engine.repos.get(&repo) else { continue };
            known.tree.lock().unwrap_or_else(PoisonError::into_inner).changed();
            let mut paths: Vec<String> = paths.into_iter().collect();
            paths.sort_unstable();
            engine.code.files_changed(&engine, &repo, &known.path, &paths).await;
            let (engine, updated) = (engine.clone(), paths.clone());
            blocking(move || {
                if let Some(index) = known.index.write().unwrap_or_else(PoisonError::into_inner).as_mut() {
                    index.update(&updated);
                }
                // An event without a path comes from Git: a commit or another branch.
                engine.live(Live::FilesChanged { repo: repo.clone(), paths });
                read_status(&engine, &repo);
            })
            .await;
        }
    }
}

fn read_status(engine: &Shared, repo: &RepoId) -> Option<RepoStatus> {
    let known = engine.repos.get(repo)?;
    let status = match engine.git.repo(&known.path).status() {
        Ok(status) => status,
        Err(error) => {
            tracing::debug!(%error, "no status for a repository");
            return None;
        }
    };
    let old = known.status.lock().unwrap_or_else(PoisonError::into_inner).replace(status.clone());
    if old.as_ref() != Some(&status) {
        engine.live(Live::RepoStatus { repo: repo.clone(), status: status.clone() });
    }
    Some(status)
}

pub async fn status(engine: &Shared, repo: &RepoId) -> Result<RepoStatus, Refusal> {
    let root = engine.place(repo)?.path;
    let known = engine.repos.get(repo).and_then(|k| k.status.lock().unwrap_or_else(PoisonError::into_inner).clone());
    if let Some(status) = known {
        return Ok(status);
    }
    let engine = engine.clone();
    let repo = repo.clone();
    blocking(move || match read_status(&engine, &repo) {
        Some(status) => Ok(status),
        None => engine.git.repo(root).status().map_err(failed),
    })
    .await
}

/// Files of the workspace whose path looks like `text`. The first search of a repository reads its list.
pub async fn find(
    engine: &Shared,
    workspace: &WorkspaceId,
    text: String,
    limit: usize,
) -> Result<Vec<FoundFile>, Refusal> {
    let (known, unfollowed) = {
        let state = engine.state();
        let repos = state.workspaces.get(workspace).map(|workspace| workspace.repos.clone()).unwrap_or_default();
        let mut known: Vec<(RepoId, Followed)> = Vec::new();
        let mut unfollowed: Vec<(RepoId, PathBuf)> = Vec::new();
        for id in repos {
            match engine.repos.get(&id) {
                Some(followed) => known.push((id, followed)),
                // The engine follows a repository a moment after it opens. Its files are on the disk already.
                None => unfollowed.extend(state.repos.get(&id).map(|repo| (id, repo.path.clone()))),
            }
        }
        (known, unfollowed)
    };
    let recent = engine.files.recent();
    blocking(move || {
        for (id, known) in &known {
            if known.index.read().unwrap_or_else(PoisonError::into_inner).is_some() {
                continue;
            }
            match FileIndex::read(id.clone(), &known.path) {
                Ok(index) => *known.index.write().unwrap_or_else(PoisonError::into_inner) = Some(index),
                Err(error) => tracing::warn!(%error, "the files of a repository are not readable"),
            }
        }
        let read = |(id, path): (RepoId, PathBuf)| FileIndex::read(id, &path).ok();
        let fresh: Vec<FileIndex> = unfollowed.into_iter().filter_map(read).collect();
        let guards: Vec<_> =
            known.iter().map(|(_, known)| known.index.read().unwrap_or_else(PoisonError::into_inner)).collect();
        let indexes: Vec<&FileIndex> = guards.iter().filter_map(|guard| guard.as_ref()).chain(&fresh).collect();
        Ok(search::find_files(&indexes, &text, &recent, limit))
    })
    .await
}

/// Opens a repository in a workspace. A submodule knows its parent, in whatever order the two of them open.
pub async fn open(engine: &Shared, workspace: WorkspaceId, path: PathBuf) -> Result<(), Refusal> {
    // A parent and its submodule that open at the same time would not see each other.
    let _gate = engine.repos.opening.lock().await;
    let git = engine.git.clone();
    let shown = path.display().to_string();
    let info = blocking(move || git.open(&path)).await.map_err(|error| {
        Refusal::new(RefusalCode::NotFound, format!("{shown} is not a Git repository that the app can read. {error}"))
    })?;
    let path = info.path.clone();
    opened(engine, workspace, info).await?;
    let orphans: Vec<(WorkspaceId, PathBuf)> = {
        let state = engine.state();
        let inside = state.repos.values().filter(|r| r.parent.is_none() && r.path != path && r.path.starts_with(&path));
        let owner = |repo: &Repo| state.workspaces.values().find(|w| w.repos.contains(&repo.id)).map(|w| w.id.clone());
        inside.filter_map(|repo| Some((owner(repo)?, repo.path.clone()))).collect()
    };
    for (workspace, orphan) in orphans {
        let git = engine.git.clone();
        if let Ok(info) = blocking(move || git.open(&orphan)).await
            && info.parent.as_ref() == Some(&path)
        {
            opened(engine, workspace, info).await?;
        }
    }
    engine.forge.wake();
    Ok(())
}

async fn opened(engine: &Shared, workspace: WorkspaceId, info: git::RepoInfo) -> Result<(), Refusal> {
    let parent = info
        .parent
        .as_ref()
        .and_then(|parent| engine.state().repos.values().find(|repo| &repo.path == parent).map(|repo| repo.id.clone()));
    let repo = info.into_repo(RepoId::new(), parent);
    engine.brain.told(core_logic::Fact::RepoOpened { workspace, repo }).await
}

/// The repository is now in `path`. Its worktrees learn the new folder before the threads go there.
pub async fn move_to(engine: &Shared, repo: &RepoId, path: PathBuf) -> Result<(), Refusal> {
    let old = engine.repo(repo)?;
    let git = engine.git.clone();
    let shown = path.display().to_string();
    let info = blocking(move || git.open(&path)).await.map_err(|error| {
        Refusal::new(RefusalCode::NotFound, format!("{shown} is not a Git repository that the app can read. {error}"))
    })?;
    let worktrees: Vec<PathBuf> = {
        let state = engine.state();
        let threads = state.threads.values().filter(|thread| !thread.archived);
        let threads = threads.filter(|thread| thread.place_of(&old).worktree().is_some());
        threads.filter_map(|thread| thread.folder_of(repo).cloned()).collect()
    };
    if !worktrees.is_empty() {
        let (git, top) = (engine.git.clone(), info.path.clone());
        if let Err(error) = blocking(move || git.repo(&top).repair_worktrees(&worktrees)).await {
            tracing::warn!(%error, "the worktrees of a moved repository do not find it");
        }
    }
    let repo = info.into_repo(old.id, old.parent);
    engine.brain.told(core_logic::Fact::RepoRead { repo }).await
}

/// A repository learns the first commit and the remote that it did not have when the app took it, so a move finds it
/// later and its pull requests show. It had none when it had no commit or no remote yet.
pub async fn read_missing(engine: Shared) {
    let unread: Vec<Repo> = engine
        .state()
        .repos
        .values()
        .filter(|repo| (repo.root.is_none() || repo.slug.is_none()) && repo.path.is_dir())
        .cloned()
        .collect();
    for old in unread {
        let (git, path, root, slug) = (engine.git.clone(), old.path.clone(), old.root.clone(), old.slug.clone());
        let (root, slug) = blocking(move || {
            let root = root.or_else(|| git.first_commit(&path));
            (root, slug.or_else(|| git.slug(&path).ok().flatten()))
        })
        .await;
        let repo = Repo { root, slug, ..old.clone() };
        if repo == old {
            continue;
        }
        if let Err(refusal) = engine.brain.told(core_logic::Fact::RepoRead { repo }).await {
            tracing::warn!(%refusal, "what the app read of a repository is not kept");
        }
    }
}

/// Whether the folder of the repository is gone, and where the same history is now.
pub async fn moved(engine: &Shared, repo: &RepoId) -> Result<MovedRepo, Refusal> {
    let repo = engine.repo(repo)?;
    if repo.path.is_dir() {
        return Ok(MovedRepo::default());
    }
    let known: HashSet<PathBuf> = engine.state().repos.values().map(|repo| repo.path.clone()).collect();
    let mut roots = crate::queries::search_roots(engine);
    roots.extend(repo.path.parent().filter(|parent| parent.is_dir()).map(Path::to_path_buf));
    roots.sort();
    roots.dedup();
    let git = engine.git.clone();
    let found = blocking(move || match (&repo.root, &repo.slug) {
        (Some(root), _) => git.copies_of(&roots, root),
        (None, Some(slug)) => git.clones_of(&roots, slug),
        (None, None) => Vec::new(),
    })
    .await;
    let candidates = found
        .into_iter()
        .filter(|path| !known.contains(path))
        .take(MOVED_CANDIDATES)
        .map(|path| FoundRepo { name: git::folder_name(&path), path, last_commit: None })
        .collect();
    Ok(MovedRepo { missing: true, candidates })
}

/// Makes the folder of a thread in a repository, or keeps the reason for its messages.
pub async fn give_folder(engine: &Shared, thread: &ThreadId, repo: &RepoId) {
    engine.repos.without_folder().remove(&(thread.clone(), repo.clone()));
    if let Err(refusal) = worktree(engine, thread, repo).await {
        engine.repos.refused_folder(thread, repo, &refusal);
    }
}

/// The folder of a thread in a repository. A thread that corrects a pull request goes on its branch. Another one gets a
/// folder and a branch of its own.
async fn worktree(engine: &Shared, thread: &ThreadId, repo: &RepoId) -> Result<(), Refusal> {
    let (thread, repo) = (engine.thread(thread)?, engine.repo(repo)?);
    // Two messages can ask for the folder before the first answer, for example with a stop between them.
    if thread.folder_of(&repo.id).is_some() {
        return Ok(());
    }
    let under = engine.options.folder.join("worktrees").join(repo.id.as_str());
    let own = branch_name(engine, &thread, &repo)?;
    let pull = {
        let state = engine.state();
        let is_here = |pull: &&Pull| pull.state == PullState::Open && pull.repo.as_ref() == Some(&repo.id);
        thread.pulls().filter_map(|id| state.pulls.get(id)).find(is_here).cloned()
    };
    let pull = match pull {
        Some(pull) => forge::have_commits(engine, &pull.id)
            .await
            .inspect_err(|refusal| tracing::info!(%refusal, "a correction starts without the commits"))
            .ok()
            .map(|(pull, _)| pull),
        None => None,
    };
    let busy = |other: &Thread| {
        matches!(other.status, ThreadStatus::Working | ThreadStatus::Waiting)
            || matches!(other.activity, Activity::ReadyToShip { .. })
    };
    let used = folders_of_others(engine, &thread.id, busy);
    // The branch of a work becomes a pull request, so it leaves out the commits that the user did not push.
    let is_work = thread.work.is_some();
    let git = engine.git.clone();
    let (id, clone) = (repo.id.clone(), repo.path.clone());
    let made = blocking(move || {
        let clone = git.repo(&clone);
        match pull {
            Some(pull) => pull_folder(&git, &clone, &pull, &under, &own, &used),
            None => {
                let start = if is_work { clone.base_rev()? } else { None };
                clone.add_worktree(&under, &own, start.as_deref()).map(|tree| tree.path)
            }
        }
    });
    let cwd = made.await.map_err(failed)?;
    engine.brain.told(core_logic::Fact::WorktreeReady { thread: thread.id, repo: Some(id), cwd }).await
}

fn folders_of_others(engine: &Engine, except: &ThreadId, is_wanted: impl Fn(&Thread) -> bool) -> HashSet<PathBuf> {
    let state = engine.state();
    let others = state.threads.values().filter(|other| other.id != *except && !other.archived && is_wanted(other));
    others.flat_map(|other| other.cwd.iter().chain(other.folders.values())).cloned().collect()
}

/// A folder on the branch of the pull request, at its last commit. Git gives a branch to one folder at a time, so a
/// branch where another thread works makes a new one from the same commit. So does a branch of a fork that has the name
/// of the default branch or of the base: the one here is not the branch of the pull request.
fn pull_folder(
    git: &git::Git,
    clone: &git::Repo,
    pull: &Pull,
    under: &Path,
    own: &str,
    used: &HashSet<PathBuf>,
) -> git::Result<PathBuf> {
    let (branch, head) = (pull.head.branch.as_str(), pull.head.sha.as_str());
    if branch == pull.base.branch || clone.is_base(branch)? {
        return Ok(clone.add_worktree(under, own, Some(head))?.path);
    }
    let holder = clone.worktrees()?.into_iter().find(|tree| !tree.missing && tree.branch.as_deref() == Some(branch));
    let is_local = clone.has_branch(branch)?;
    let path = match holder {
        Some(tree) if used.contains(&tree.path) => return Ok(clone.add_worktree(under, own, Some(head))?.path),
        Some(tree) => tree.path,
        None if is_local => clone.worktree_on(under, branch)?.path,
        None => return Ok(clone.add_worktree(under, branch, Some(head))?.path),
    };
    // A branch with commits of its own stays as the user left it, and Claude reads that it is not at the last commit.
    if let Err(error) = git.repo(&path).fast_forward(head) {
        tracing::info!(%error, "the branch of a pull request does not go to its last commit");
    }
    Ok(path)
}

pub fn branch_name(engine: &Engine, thread: &Thread, repo: &Repo) -> Result<String, Refusal> {
    let values = Values::default().with("slug", slug(&thread.title, &thread.id)).with("repo", &repo.name);
    engine.write(&prompts::BRANCH, Some(&prompt::scope_of(repo)), &values)
}

/// Words from the title of a thread. The end of the identifier makes the result unique.
fn slug(title: &str, thread: &ThreadId) -> String {
    let mut slug = String::new();
    for c in title.chars().take(40) {
        match c {
            'a'..='z' | '0'..='9' => slug.push(c),
            'A'..='Z' => slug.push(c.to_ascii_lowercase()),
            'é' | 'è' | 'ê' | 'ë' | 'É' => slug.push('e'),
            'à' | 'â' => slug.push('a'),
            'ç' => slug.push('c'),
            _ if !slug.ends_with('-') && !slug.is_empty() => slug.push('-'),
            _ => {}
        }
    }
    let id = thread.as_str();
    let end = &id[id.len().saturating_sub(6)..];
    format!("{}-{end}", slug.trim_end_matches('-')).trim_start_matches('-').to_string()
}

/// Deletes the worktrees of a thread that is gone, unless one has work that no branch of a remote has.
pub async fn leave_worktrees(engine: &Shared, thread: &Thread) {
    let ours = engine.options.folder.join("worktrees");
    let used = folders_of_others(engine, &thread.id, |_| true);
    let is_free = |(repo, folder): &(Repo, PathBuf)| {
        thread.place_of(repo).worktree().is_some() && folder.starts_with(&ours) && !used.contains(folder)
    };
    let folders: Vec<(Repo, PathBuf)> = engine.folders(thread).into_iter().filter(is_free).collect();
    if folders.is_empty() {
        return;
    }
    let _gate = engine.copies.gate.lock().await;
    let git = engine.git.clone();
    blocking(move || {
        for (repo, folder) in folders {
            let clean = git.repo(&folder).standing().is_ok_and(|standing| standing.dirty == 0 && !standing.loose);
            if clean && let Err(error) = git.repo(&repo.path).remove_worktree(&folder, false) {
                tracing::warn!(%error, "a worktree was not deleted");
            }
        }
    })
    .await;
}

/// Makes again the worktrees that left with the archive of the thread. Claude Code finds a conversation by its folder, so
/// each one comes back at its place.
pub async fn bring_back(engine: &Shared, thread: &ThreadId) -> Result<(), Refusal> {
    let thread = engine.thread(thread)?;
    let ours = engine.options.folder.join("worktrees");
    let is_gone = |(repo, folder): &(Repo, PathBuf)| {
        thread.place_of(repo).worktree().is_some() && folder.starts_with(&ours) && !folder.is_dir()
    };
    let gone: Vec<(Repo, PathBuf)> = engine.folders(&thread).into_iter().filter(is_gone).collect();
    if thread.is_review() || gone.is_empty() {
        return Ok(());
    }
    let own = |(repo, folder): (Repo, PathBuf)| {
        let end = Timestamp::now().0;
        branch_name(engine, &thread, &repo).map(|branch| (repo, folder, format!("{branch}-{end}")))
    };
    let gone = gone.into_iter().map(own).collect::<Result<Vec<_>, Refusal>>()?;
    let _gate = engine.copies.gate.lock().await;
    let git = engine.git.clone();
    let made = blocking(move || {
        gone.iter().try_for_each(|(repo, folder, other)| git.repo(&repo.path).worktree_again(folder, other))
    });
    made.await.map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_branch_name_comes_from_the_title() {
        let thread = ThreadId::from("th_0199abcdef");
        assert_eq!(slug("Corrige l’écran des réglages !", &thread), "corrige-l-ecran-des-reglages-abcdef");
        assert_eq!(slug("", &thread), "abcdef");
    }
}
