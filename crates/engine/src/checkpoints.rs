//! The state of the files before each turn, and what a turn changed.

use crate::{Engine, Shared, blocking, days, failed, not_found};
use core_logic::Fact;
use protocol::*;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

const REFERENCES: &str = "refs/app-checkpoints";
/// A restore saves the files first, under the name of the checkpoint with this start.
const UNDO: &str = "undo_";
const GONE: &str = "The app forgot this block when it started again. Ask Claude to write it again.";

/// Only a thread that writes files needs a way back.
fn writes(thread: &Thread) -> bool {
    thread.kind == ThreadKind::Work
}

fn sizes(keep: &Keep) -> git::Sizes {
    const MEGABYTE: u64 = 1024 * 1024;
    git::Sizes {
        file: u64::from(keep.checkpoint_file_mb) * MEGABYTE,
        total: u64::from(keep.checkpoint_total_mb) * MEGABYTE,
    }
}

pub async fn save(engine: &Shared, thread: &ThreadId, turn: &TurnId) -> Result<(), Refusal> {
    let thread = engine.thread(thread)?;
    let folders = engine.folders(&thread);
    if !writes(&thread) || folders.is_empty() {
        return Ok(());
    }
    if let Some((_, folder)) = folders.iter().find(|(_, folder)| !folder.is_dir()) {
        let detail = format!("the folder {} does not exist", folder.display());
        return Err(Refusal::new(RefusalCode::NotFound, detail));
    }
    let (git, id) = (engine.git.clone(), CheckpointId::new());
    let name = id.to_string();
    let sizes = sizes(&engine.state().settings.keep);
    let saved = blocking(move || {
        let save = |(repo, folder): (Repo, PathBuf)| {
            let report = git.repo(folder).checkpoints(REFERENCES).with_sizes(sizes).save(&name)?;
            if !report.skipped.is_empty() {
                tracing::info!(files = report.skipped.len(), "a checkpoint left files out");
            }
            Ok((repo.id, report.commit))
        };
        folders.into_iter().map(save).collect::<git::Result<Vec<_>>>()
    });
    let repos = saved.await.map_err(|error| {
        let detail = format!("the files of this message cannot be put back later. {error}");
        Refusal::new(RefusalCode::Failed, detail)
    })?;
    let checkpoint = Checkpoint { id, thread: thread.id, turn: turn.clone(), repos, at: Timestamp::now() };
    engine.brain.told(Fact::CheckpointMade { checkpoint }).await
}

/// The folder of each repository of a checkpoint, if the thread still has it.
fn places(engine: &Engine, checkpoint: &Checkpoint) -> Result<Vec<(Repo, PathBuf)>, Refusal> {
    let thread = engine.thread(&checkpoint.thread)?;
    let mut folders = engine.folders(&thread);
    folders.retain(|(repo, _)| checkpoint.repos.iter().any(|(id, _)| id == &repo.id));
    Ok(folders)
}

fn find(engine: &Engine, id: &CheckpointId) -> Result<Checkpoint, Refusal> {
    engine.state().checkpoints.get(id).cloned().ok_or_else(|| not_found("this checkpoint is gone"))
}

/// Tells the state which files a turn changed.
pub async fn measure(engine: &Shared, turn: &TurnId) -> Result<(), Refusal> {
    let turn = engine.turn(turn)?;
    let Some(checkpoint) = turn.checkpoint.as_ref().and_then(|id| find(engine, id).ok()) else { return Ok(()) };
    let diffs = diffs(engine, &checkpoint).await?;
    let thread = engine.thread(&checkpoint.thread)?;
    let mut changed = Vec::new();
    for (repo, files) in diffs {
        let place = thread.place_of(&repo);
        changed.extend(files.into_iter().map(|file| FileStat {
            repo: place.clone(),
            path: file.path,
            old_path: file.old_path,
            added: file.added,
            removed: file.removed,
        }));
    }
    let left = if changed.is_empty() { left_over(engine, &thread).await? } else { 0 };
    engine.brain.told(Fact::Measured { turn: turn.id, changed, left }).await
}

/// The repository and the path of a file that Claude changed.
pub type Touched = HashSet<(RepoId, String)>;

/// The files that the turns of a thread changed, from the turn `from` on. The files of a turn that the user took out
/// of the thread are there too.
pub fn touched(engine: &Engine, thread: &ThreadId, from: u32) -> Result<Touched, Refusal> {
    let turns = {
        let thread = thread.clone();
        engine.readers.with(move |reader| reader.turns_from(&thread, from))?
    };
    let mut written = Touched::new();
    for turn in turns.iter().filter(|turn| turn.state == TurnState::Interrupted && turn.changed.is_empty()) {
        written.extend(written_in(engine, thread, turn.index)?);
    }
    let names = |file: FileStat| {
        let repo = file.repo;
        file.old_path.into_iter().chain([file.path]).map(move |path| (repo.clone(), path))
    };
    let left = engine.thread(thread)?.left.into_iter().filter(|file| file.turn >= from);
    let left = left.map(|file| (file.repo, file.path));
    Ok(turns.into_iter().flat_map(|turn| turn.changed).flat_map(names).chain(written).chain(left).collect())
}

/// The files that Claude wrote with its tools. The app stopped in the middle of this turn, so no measure tells more, and
/// a measure at the next start would count what the user wrote since.
fn written_in(engine: &Engine, thread: &ThreadId, turn: u32) -> Result<Touched, Refusal> {
    let thread = engine.thread(thread)?;
    let places: Vec<(RepoId, PathBuf)> = {
        let state = engine.state();
        let repos = thread.repos().filter_map(|id| state.repos.get(id));
        repos.filter_map(|repo| Some((thread.place_of(repo), thread.folder_of(&repo.id)?.clone()))).collect()
    };
    let page = engine.readers.with(move |reader| reader.thread_page(thread, Some(turn + 1), 1))?;
    let file = |step: Step| match step.body {
        StepBody::Tool(tool) if matches!(tool.verb, ToolVerb::Edit | ToolVerb::Write) => {
            Some(PathBuf::from(tool.target))
        }
        _ => None,
    };
    // The target is relative to the first folder, or absolute.
    let placed = |file: PathBuf| {
        let first = places.first()?;
        let file = first.1.join(file);
        let (place, folder) = places.iter().find(|(_, folder)| file.starts_with(folder))?;
        Some((place.clone(), file.strip_prefix(folder).ok()?.to_string_lossy().into_owned()))
    };
    Ok(page.steps.into_iter().filter_map(file).filter_map(placed).collect())
}

/// The count of the files that an earlier turn changed and that no commit has.
async fn left_over(engine: &Shared, thread: &Thread) -> Result<u32, Refusal> {
    if touched(engine, &thread.id, 0)?.is_empty() {
        return Ok(0);
    }
    let repos = changes(engine, &thread.id).await?;
    Ok(repos.iter().map(|repo| repo.by_claude.len() as u32).sum())
}

/// The files that the turns changed from the one of the checkpoint on, and that are not as in the checkpoint now.
pub async fn still_changed(engine: &Shared, id: &CheckpointId, touched: Touched) -> Result<Touched, Refusal> {
    let checkpoint = find(engine, id)?;
    let thread = engine.thread(&checkpoint.thread)?;
    let diffs = diffs(engine, &checkpoint).await?;
    let changed = diffs.into_iter().flat_map(|(repo, files)| {
        let place = thread.place_of(&repo);
        let paths = files.into_iter().flat_map(|file| file.old_path.into_iter().chain([file.path]));
        paths.map(move |path| (place.clone(), path)).collect::<Vec<_>>()
    });
    let changed: Touched = changed.collect();
    Ok(touched.intersection(&changed).cloned().collect())
}

/// Whether a file changed since the checkpoint of the turn.
pub async fn turn_changed(engine: &Shared, turn: &Turn) -> bool {
    let Some(checkpoint) = turn.checkpoint.as_ref().and_then(|id| find(engine, id).ok()) else { return false };
    diffs(engine, &checkpoint).await.is_ok_and(|diffs| diffs.iter().any(|(_, files)| !files.is_empty()))
}

async fn diffs(engine: &Shared, checkpoint: &Checkpoint) -> Result<Vec<(Repo, Vec<FileDiff>)>, Refusal> {
    let (git, id, places) = (engine.git.clone(), checkpoint.id.to_string(), places(engine, checkpoint)?);
    blocking(move || {
        let diff = |(repo, folder): (Repo, PathBuf)| {
            let files = git.repo(folder).checkpoints(REFERENCES).changes_since(&id, None)?;
            Ok((repo, files))
        };
        places.into_iter().map(diff).collect::<git::Result<Vec<_>>>().map_err(failed)
    })
    .await
}

pub async fn restore(engine: &Shared, id: &CheckpointId) -> Result<(), Refusal> {
    let files = put_back(engine, id).await?;
    engine.brain.told(Fact::Restored { checkpoint: id.clone(), files, block: None }).await
}

/// The files that a restore changes in each repository: the ones that the turns changed from the checkpoint on. What the
/// user or another thread wrote in the same folder stays.
fn scope(engine: &Engine, checkpoint: &Checkpoint) -> Result<impl Fn(&Repo) -> HashSet<String> + use<>, Refusal> {
    let (thread, turn) = (engine.thread(&checkpoint.thread)?, engine.turn(&checkpoint.turn)?);
    let touched = touched(engine, &thread.id, turn.index)?;
    Ok(move |repo: &Repo| {
        let place = thread.place_of(repo);
        touched.iter().filter(|(of, _)| *of == place).map(|(_, path)| path.clone()).collect()
    })
}

/// Puts back the files of the checkpoint and keeps the current files under an undo reference. Gives the count of files.
pub async fn put_back(engine: &Shared, id: &CheckpointId) -> Result<u32, Refusal> {
    let checkpoint = find(engine, id)?;
    let scope = scope(engine, &checkpoint)?;
    let (git, name, places) = (engine.git.clone(), id.to_string(), places(engine, &checkpoint)?);
    let files = blocking(move || {
        let mut files = 0;
        for (known, folder) in places {
            let repo = git.repo(folder);
            let checkpoints = repo.checkpoints(REFERENCES).only(scope(&known));
            checkpoints.save(&format!("{UNDO}{name}_{}", Timestamp::now().0))?;
            files += checkpoints.restore(&name)?.len();
        }
        Ok::<_, git::Error>(files as u32)
    });
    files.await.map_err(failed)
}

/// A block of a turn: the checkpoint before the turn, the repository, the file, and the first line of the block.
type Block = (CheckpointId, RepoId, String, u32);

/// The blocks that the user took out, with their patch, so that a click puts one back. They live until the engine
/// stops.
#[derive(Default)]
pub struct Taken(Mutex<HashMap<Block, Vec<u8>>>);

impl Taken {
    fn lock(&self) -> MutexGuard<'_, HashMap<Block, Vec<u8>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The files on the disk against the checkpoint, with the name that each repository has in the thread.
pub async fn since(engine: &Shared, id: &CheckpointId) -> Result<Vec<RepoChanges>, Refusal> {
    let checkpoint = find(engine, id)?;
    let thread = engine.thread(&checkpoint.thread)?;
    let diffs = diffs(engine, &checkpoint).await?;
    let changes =
        |(repo, files)| RepoChanges { repo: thread.place_of(&repo), branch: None, files, by_claude: Vec::new() };
    Ok(diffs.into_iter().map(changes).collect())
}

/// Takes one block of the changes since the checkpoint out of its file, or puts back one that the engine took out.
pub async fn revert_block(
    engine: &Shared,
    id: &CheckpointId,
    paths: Vec<String>,
    block: RevertedBlock,
) -> Result<(), Refusal> {
    let checkpoint = find(engine, id)?;
    let thread = engine.thread(&checkpoint.thread)?;
    let (_, folder) = places(engine, &checkpoint)?
        .into_iter()
        .find(|(repo, _)| thread.place_of(repo) == block.repo)
        .ok_or_else(|| not_found("this repository has no checkpoint"))?;
    let key = (id.clone(), block.repo.clone(), block.path.clone(), block.line);
    let kept = match block.back {
        true => Some(engine.taken.lock().get(&key).cloned().ok_or_else(|| not_found(GONE))?),
        false => None,
    };
    let (git, name, line, back) = (engine.git.clone(), id.to_string(), block.line, block.back);
    let patch = blocking(move || {
        let repo = git.repo(folder);
        let patch = match kept {
            Some(patch) => patch,
            None => repo.checkpoints(REFERENCES).hunk(&name, &paths, line)?,
        };
        repo.apply(&patch, !back)?;
        Ok::<_, git::Error>(patch)
    });
    let patch = patch.await.map_err(failed)?;
    if back {
        engine.taken.lock().remove(&key);
    } else {
        engine.taken.lock().insert(key, patch);
    }
    engine.brain.told(Fact::Restored { checkpoint: id.clone(), files: 1, block: Some(block) }).await
}

pub async fn plan(engine: &Shared, id: &CheckpointId) -> Result<Vec<RestorePlan>, Refusal> {
    let checkpoint = find(engine, id)?;
    let thread = engine.thread(&checkpoint.thread)?;
    let counts: HashMap<(RepoId, String), (u32, u32)> = diffs(engine, &checkpoint)
        .await?
        .into_iter()
        .flat_map(|(repo, files)| {
            files.into_iter().map(move |file| ((repo.id.clone(), file.path), (file.added, file.removed)))
        })
        .collect();
    let (git, name, places) = (engine.git.clone(), id.to_string(), places(engine, &checkpoint)?);
    let scope = scope(engine, &checkpoint)?;
    blocking(move || {
        let plan = |(repo, folder): (Repo, PathBuf)| {
            let preview = git.repo(folder).checkpoints(REFERENCES).only(scope(&repo)).preview(&name)?;
            let place = thread.place_of(&repo);
            let stat = |path: String| {
                // The restore does the opposite of the change.
                let (added, removed) = counts.get(&(repo.id.clone(), path.clone())).copied().unwrap_or_default();
                FileStat { repo: place.clone(), path, old_path: None, added: removed, removed: added }
            };
            Ok(RestorePlan {
                repo: place.clone(),
                files: preview.files.into_iter().map(|file| stat(file.path)).collect(),
                skipped: preview.skipped.into_iter().map(|file| (file.path, reason(file.reason).into())).collect(),
            })
        };
        places.into_iter().map(plan).collect::<git::Result<Vec<_>>>().map_err(failed)
    })
    .await
}

fn reason(reason: git::SkipReason) -> &'static str {
    match reason {
        git::SkipReason::TooLarge => "too_large",
        git::SkipReason::OverBudget => "over_budget",
        git::SkipReason::Unreadable => "unreadable",
    }
}

/// What is not committed in the repositories of a thread, with the files that its turns changed.
pub async fn changes(engine: &Shared, thread: &ThreadId) -> Result<Vec<RepoChanges>, Refusal> {
    let id = thread.clone();
    let thread = engine.thread(thread)?;
    let (git, folders) = (engine.git.clone(), engine.folders(&thread));
    let repos = blocking(move || {
        let read = |(repo, folder): (Repo, PathBuf)| {
            let place = thread.place_of(&repo);
            let repo = git.repo(folder);
            let branch = repo.status()?.branch;
            Ok(RepoChanges { repo: place, branch, files: repo.working_diff(None, None)?, by_claude: Vec::new() })
        };
        folders.into_iter().map(read).collect::<git::Result<Vec<_>>>().map_err(failed)
    })
    .await?;
    Ok(mark_claude(engine, &id, repos))
}

/// All that changed since the first checkpoint of the thread, committed or not. A thread without a checkpoint
/// has only what is not committed.
pub async fn all_changes(engine: &Shared, thread: &ThreadId) -> Result<Vec<RepoChanges>, Refusal> {
    let first = engine.state().checkpoints.values().filter(|c| &c.thread == thread).min_by_key(|c| c.at).cloned();
    let Some(first) = first else { return changes(engine, thread).await };
    let repos = since(engine, &first.id).await?;
    Ok(mark_claude(engine, thread, repos))
}

pub fn mark_claude(engine: &Engine, thread: &ThreadId, mut repos: Vec<RepoChanges>) -> Vec<RepoChanges> {
    let changed = touched(engine, thread, 0).unwrap_or_default();
    for repo in &mut repos {
        let of_claude = repo.files.iter().filter(|file| changed.contains(&(repo.repo.clone(), file.path.clone())));
        repo.by_claude = of_claude.map(|file| file.path.clone()).collect();
    }
    repos
}

/// Deletes the checkpoints that are too old or too many, then the ones that the state does not know.
#[tracing::instrument(name = "checkpoints.prune", skip_all)]
pub async fn prune(engine: &Shared) {
    let (old, keep, limit, repos) = {
        let state = engine.state();
        let all: Vec<Checkpoint> = state.checkpoints.values().cloned().collect();
        let limit = Timestamp::now() - days(state.settings.keep.checkpoints_days);
        let old = too_old(all, limit, state.settings.keep.checkpoints_per_thread as usize);
        let keep: HashSet<String> =
            state.checkpoints.keys().filter(|id| !old.contains(id)).map(ToString::to_string).collect();
        (old, keep, limit, state.repos.values().map(|repo| repo.path.clone()).collect::<Vec<_>>())
    };
    for checkpoint in old {
        let _ = engine.brain.told(Fact::CheckpointPruned { checkpoint }).await;
    }
    let git = engine.git.clone();
    blocking(move || {
        for folder in repos {
            let repo = git.repo(folder);
            let checkpoints = repo.checkpoints(REFERENCES);
            let Ok(saved) = checkpoints.list() else { continue };
            // An undo, or a checkpoint that a turn made during this function, is not in the state.
            let recent =
                saved.into_iter().filter(|(id, at)| *at > limit && (id.starts_with(UNDO) || !keep.contains(id)));
            let keep: HashSet<String> = keep.iter().cloned().chain(recent.map(|(id, _)| id)).collect();
            if let Err(error) = checkpoints.prune(&keep) {
                tracing::warn!(%error, "old checkpoints were not deleted");
            }
        }
    })
    .await;
}

fn too_old(mut all: Vec<Checkpoint>, limit: Timestamp, by_thread: usize) -> Vec<CheckpointId> {
    all.sort_by_key(|checkpoint| std::cmp::Reverse(checkpoint.at));
    let mut counts: HashMap<ThreadId, usize> = HashMap::new();
    all.into_iter()
        .filter(|checkpoint| {
            let count = counts.entry(checkpoint.thread.clone()).or_default();
            *count += 1;
            *count > by_thread || checkpoint.at < limit
        })
        .map(|checkpoint| checkpoint.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_keeps_its_last_checkpoints() {
        let day = 24 * 3600 * 1000;
        let checkpoint = |id: usize, thread: &str, at: i64| Checkpoint {
            id: format!("cp_{id}").as_str().into(),
            thread: thread.into(),
            turn: "t".into(),
            repos: Vec::new(),
            at: Timestamp(at),
        };
        let mut all: Vec<_> = (0..7).map(|i| checkpoint(i, "a", 20 * day + i as i64)).collect();
        all.push(checkpoint(900, "b", 20 * day));
        all.push(checkpoint(901, "b", 2 * day));
        let mut old = too_old(all, Timestamp(7 * day), 5);
        old.sort();
        assert_eq!(old, ["cp_0".into(), "cp_1".into(), CheckpointId::from("cp_901")]);
    }
}
