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

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The entry itself. A symbolic link is not its target.
fn entry(root: &Path, path: &str) -> Result<PathBuf, Refusal> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    inside(root, path)?;
    let folder = if folder.is_empty() { root.canonicalize().map_err(failed)? } else { inside(root, folder)? };
    let entry = folder.join(name);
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
