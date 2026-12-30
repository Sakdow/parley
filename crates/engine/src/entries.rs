//! The changes that the explorer makes to the tree: a new folder, a new name, the trash.

use crate::{Shared, blocking, failed, files::inside};
use protocol::*;
use std::path::{Path, PathBuf};

pub async fn create_folder(engine: &Shared, id: &RepoId, path: String) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let name = path.clone();
    blocking(move || {
        let folder = free(&repo.path, &name)?;
        std::fs::create_dir_all(folder).map_err(failed)
    })
    .await?;
    engine.repos.touched(id, vec![path]);
    Ok(())
}

pub async fn rename(engine: &Shared, id: &RepoId, from: String, to: String) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let (old, new) = (from.clone(), to.clone());
    blocking(move || {
        let source = entry(&repo.path, &old)?;
        // On a disk that ignores the case, `Name` and `name` are the same file.
        let same = old.eq_ignore_ascii_case(&new) && old != new;
        let target = if same { source.with_file_name(last(&new)) } else { free(&repo.path, &new)? };
        if target.starts_with(&source) && target != source {
            return Err(Refusal::new(RefusalCode::Invalid, "a folder cannot go inside itself"));
        }
        if let Some(folder) = target.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        std::fs::rename(source, target).map_err(failed)
    })
    .await?;
    engine.repos.touched(id, vec![from, to]);
    Ok(())
}

pub async fn remove(engine: &Shared, id: &RepoId, path: String) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let name = path.clone();
    blocking(move || trash::delete(entry(&repo.path, &name)?).map_err(failed)).await?;
    engine.repos.touched(id, vec![path]);
    Ok(())
}

/// Takes an entry out of the trash of the system, to the place that it left.
pub async fn restore(engine: &Shared, id: &RepoId, path: String) -> Result<(), Refusal> {
    let repo = engine.place(id)?;
    let name = path.clone();
    blocking(move || {
        free(&repo.path, &name)?;
        take_back(&place(&repo.path, &name)?)
    })
    .await?;
    engine.repos.touched(id, vec![path]);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn take_back(place: &Path) -> Result<(), Refusal> {
    let known = trash::os_limited::list().map_err(failed)?.into_iter().filter(|item| item.original_path() == place);
    let last = known.max_by_key(|item| item.time_deleted);
    let last = last.ok_or_else(|| Refusal::new(RefusalCode::NotFound, "it is not in the trash any more"))?;
    trash::os_limited::restore_all([last]).map_err(failed)
}

/// The trash of macOS does not say where a file comes from.
#[cfg(target_os = "macos")]
fn take_back(_: &Path) -> Result<(), Refusal> {
    Err(Refusal::new(RefusalCode::NotConfigured, "the Finder puts a file back from its trash"))
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Where an entry is or was. A symbolic link is not its target.
fn place(root: &Path, path: &str) -> Result<PathBuf, Refusal> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    inside(root, path)?;
    let folder = if folder.is_empty() { root.canonicalize().map_err(failed)? } else { inside(root, folder)? };
    Ok(folder.join(name))
}

fn entry(root: &Path, path: &str) -> Result<PathBuf, Refusal> {
    let entry = place(root, path)?;
    match entry.symlink_metadata() {
        Ok(_) => Ok(entry),
        Err(_) => Err(Refusal::new(RefusalCode::NotFound, format!("{path} does not exist"))),
    }
}

fn free(root: &Path, path: &str) -> Result<PathBuf, Refusal> {
    let file = inside(root, path)?;
    match file.symlink_metadata() {
        Ok(_) => Err(Refusal::new(RefusalCode::WrongState, format!("{path} exists already"))),
        Err(_) => Ok(file),
    }
}
