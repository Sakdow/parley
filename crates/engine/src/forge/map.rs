//! The difference of a pull request and its map. Both come from the local clone, and the last ones stay in memory.

use super::{Diff, client, have_commits, refused};
use crate::{Engine, Shared, blocking, failed};
use graph::{Folder, MapInput, Other};
use protocol::*;
use review::PullAt;
use std::{collections::VecDeque, path::PathBuf, sync::Arc};

const KEPT_DIFFS: usize = 12;
const KEPT_MAPS: usize = 8;
/// The map does not read a larger file. It is data or generated code.
const MAP_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn kept<T: Clone>(list: &mut VecDeque<(String, T)>, key: &str) -> Option<T> {
    list.iter().find(|(known, _)| known == key).map(|(_, value)| value.clone())
}

fn keep<T>(list: &mut VecDeque<(String, T)>, key: String, value: T, max: usize) {
    list.push_front((key, value));
    list.truncate(max);
}

/// The difference of a pull request, from the local clone. Without a clone, it comes from the forge.
pub async fn diff(engine: &Shared, id: &PullId) -> Result<Diff, Refusal> {
    let pull = engine.pull(id)?;
    let key = format!("{id} {} {}", pull.base.sha, pull.head.sha);
    if let Some(diff) = kept(&mut engine.forge.inner().diffs, &key) {
        return Ok(diff);
    }
    let diff = match have_commits(engine, id).await {
        Ok((pull, repo)) => {
            let git = engine.git.clone();
            blocking(move || git.repo(&repo.path).range_diff(&pull.base.sha, &pull.head.sha)).await.map_err(failed)?
        }
        Err(refusal) => {
            tracing::debug!(%refusal, "the difference comes from the forge");
            client(engine).await?.diff(&PullAt::from(&pull)).await.map_err(refused)?
        }
    };
    let diff = Arc::new(diff);
    keep(&mut engine.forge.inner().diffs, key, diff.clone(), KEPT_DIFFS);
    Ok(diff)
}

/// The files of one commit, for the map.
struct Commit(git::Objects);

impl graph::Source for Commit {
    fn files(&self) -> Vec<String> {
        self.0.files().unwrap_or_default()
    }

    fn read(&self, path: &str) -> Option<Arc<str>> {
        let bytes = self.0.read(path, MAP_FILE_BYTES).ok()??;
        String::from_utf8(bytes).ok().map(Arc::from)
    }
}

/// The modules before and after the pull request, and what the user must judge first.
#[tracing::instrument(name = "forge.map", skip_all)]
pub async fn map(engine: &Shared, id: &PullId) -> Result<ArchMap, Refusal> {
    let (pull, repo) = have_commits(engine, id).await?;
    let skips = engine.state().settings.review.map_skips.clone();
    let choices = [pull.review.ignored_names.join(","), skips.join(",")].join(" ");
    let key = format!("{id} {} {} {choices}", pull.base.sha, pull.head.sha);
    let known = kept(&mut engine.forge.inner().maps, &key);
    let map = match known {
        Some(map) => map,
        None => {
            let mut files = Vec::clone(&*diff(engine, id).await?);
            files.retain(|file| !is_skipped(&file.path, &skips));
            let others = neighbours(engine, &repo.id);
            let (git, cache) = (engine.git.clone(), engine.forge.cache.clone());
            let ignored_names = pull.review.ignored_names.clone();
            let made = blocking(move || {
                let repo = git.repo(&repo.path);
                let before = Commit(repo.objects(&pull.base.sha)?);
                let after = Commit(repo.objects(&pull.head.sha)?);
                let folders: Vec<(String, Folder)> =
                    others.into_iter().filter_map(|(name, path)| Some((name, Folder::open(&path).ok()?))).collect();
                let others: Vec<Other<'_>> = folders.iter().map(|(name, source)| Other { name, source }).collect();
                let options = graph::Options { cache, ignored_names, ..graph::Options::default() };
                let input = MapInput { before: &before, after: &after, files: &files, others: &others };
                Ok::<_, git::Error>(graph::map(input, &options))
            });
            let map = Arc::new(made.await.map_err(failed)?);
            keep(&mut engine.forge.inner().maps, key, map.clone(), KEPT_MAPS);
            map
        }
    };
    let mut map = ArchMap::clone(&map);
    let state = engine.state();
    for point in &mut map.points {
        let Some(anchor) = &point.anchor else { continue };
        let about = |message: &&ReviewMessage| {
            message.pull == *id && message.anchor.path == anchor.path && message.anchor.line == anchor.line
        };
        point.message = state.messages.values().find(about).map(|message| message.id.clone());
    }
    Ok(map)
}

/// `skips` has names of folders and ends of file names.
fn is_skipped(path: &str, skips: &[String]) -> bool {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    skips.iter().filter(|skip| !skip.is_empty()).any(|skip| {
        let skip = skip.trim_matches('/');
        name.ends_with(skip) || folders.split('/').any(|folder| folder == skip)
    })
}

/// The other repositories of the same workspaces. One of them can read a name that the pull request removes.
fn neighbours(engine: &Engine, repo: &RepoId) -> Vec<(String, PathBuf)> {
    let state = engine.state();
    let mut ids: Vec<&RepoId> = state
        .workspaces
        .values()
        .filter(|workspace| workspace.repos.contains(repo))
        .flat_map(|workspace| &workspace.repos)
        .filter(|id| *id != repo)
        .collect();
    ids.sort();
    ids.dedup();
    ids.into_iter().filter_map(|id| state.repos.get(id)).map(|repo| (repo.name.clone(), repo.path.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_list_forgets_the_oldest() {
        let mut list = VecDeque::new();
        for number in 0..4 {
            keep(&mut list, number.to_string(), number, 3);
        }
        assert_eq!((kept(&mut list, "0"), kept(&mut list, "3")), (None, Some(3)));
    }
}
