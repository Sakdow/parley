//! The state of the files before each turn, and what a turn changed.

use crate::{Engine, Shared, blocking, days, failed, not_found};
use core_logic::Fact;
use protocol::*;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

const REFERENCES: &str = "refs/app-checkpoints";
/// A restore saves the files first, under the name of the checkpoint with this start.
const UNDO: &str = "undo_";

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
            added: file.added,
            removed: file.removed,
        }));
    }
    engine.brain.told(Fact::Measured { turn: turn.id, changed }).await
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
    let checkpoint = find(engine, id)?;
    let (git, name, places) = (engine.git.clone(), id.to_string(), places(engine, &checkpoint)?);
    let files = blocking(move || {
        let mut files = 0;
        for (_, folder) in places {
            let repo = git.repo(folder);
            let checkpoints = repo.checkpoints(REFERENCES);
            checkpoints.save(&format!("{UNDO}{name}_{}", Timestamp::now().0))?;
            files += checkpoints.restore(&name)?.len();
        }
        Ok::<_, git::Error>(files as u32)
    });
    let files = files.await.map_err(failed)?;
    engine.brain.told(Fact::Restored { checkpoint: id.clone(), files }).await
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
    blocking(move || {
        let plan = |(repo, folder): (Repo, PathBuf)| {
            let preview = git.repo(folder).checkpoints(REFERENCES).preview(&name)?;
            let place = thread.place_of(&repo);
            let stat = |path: String| {
                // The restore does the opposite of the change.
                let (added, removed) = counts.get(&(repo.id.clone(), path.clone())).copied().unwrap_or_default();
                FileStat { repo: place.clone(), path, added: removed, removed: added }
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

/// The changes of a thread: from its first checkpoint, or from the last commit if it has none.
pub async fn changes(engine: &Shared, thread: &ThreadId) -> Result<Vec<RepoChanges>, Refusal> {
    let thread = engine.thread(thread)?;
    let (git, folders) = (engine.git.clone(), engine.folders(&thread));
    blocking(move || {
        let read = |(repo, folder): (Repo, PathBuf)| {
            let place = thread.place_of(&repo);
            let repo = git.repo(folder);
            let branch = repo.status()?.branch;
            Ok(RepoChanges { repo: place, branch, files: repo.working_diff(None, None)? })
        };
        folders.into_iter().map(read).collect::<git::Result<Vec<_>>>().map_err(failed)
    })
    .await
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
