use crate::{
    Repo,
    error::{Error, Result},
    run::Call,
};
use std::{fs, path::PathBuf};
use tempfile::TempDir;

/// A copy of the index of the user. Git changes the copy and the original stays as it is.
pub(crate) struct TempIndex {
    folder: TempDir,
    path: PathBuf,
}

impl Repo {
    pub(crate) fn temp_index(&self) -> Result<TempIndex> {
        let index = TempIndex::empty()?;
        let original = self.git_dir()?.join("index");
        let copy = || {
            let modified = fs::metadata(&original)?.modified()?;
            fs::copy(&original, &index.path)?;
            // Git compares this time with the time of the files to find a change that has the same size.
            fs::File::options().write(true).open(&index.path)?.set_modified(modified)
        };
        match copy() {
            Err(error) if original.exists() => Err(Error::io("copy the index")(error)),
            _ => Ok(index),
        }
    }
}

impl TempIndex {
    pub fn empty() -> Result<Self> {
        let folder =
            tempfile::Builder::new().prefix("index-").tempdir().map_err(Error::io("make a temporary folder"))?;
        Ok(Self { path: folder.path().join("index"), folder })
    }

    /// A folder that disappears with the index.
    pub fn folder(&self, name: &str) -> Result<PathBuf> {
        let path = self.folder.path().join(name);
        fs::create_dir_all(&path).map_err(Error::io("make a temporary folder"))?;
        Ok(path)
    }
}

impl Call<'_> {
    pub(crate) fn index(self, index: &TempIndex) -> Self {
        self.env("GIT_INDEX_FILE", &index.path).config("core.splitIndex=false").config("core.fsmonitor=false")
    }
}
