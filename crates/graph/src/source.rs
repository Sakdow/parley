use anyhow::{Context, Result, ensure};
use ignore::WalkBuilder;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Larger files hold data, not code.
const MAX_FILE_BYTES: u64 = 2_000_000;

/// One version of a repository. Paths are relative to its root and use `/`.
pub trait Source: Sync {
    fn files(&self) -> Vec<String>;
    /// `None` if the file is missing or is not UTF-8 text.
    fn read(&self, path: &str) -> Option<Arc<str>>;
}

/// The files of a folder, without the files that `.gitignore` excludes.
#[derive(Debug, Clone)]
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn open(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let path = path.canonicalize().with_context(|| format!("cannot open the folder {}", path.display()))?;
        ensure!(path.is_dir(), "{} is not a folder. Give the root folder of a repository.", path.display());
        Ok(Self(path))
    }
}

impl Source for Folder {
    #[tracing::instrument(skip_all)]
    fn files(&self) -> Vec<String> {
        // A parent folder of the repository can ignore all of it, as a monorepo does with the clones that it holds.
        let mut files: Vec<String> = WalkBuilder::new(&self.0)
            .require_git(false)
            .parents(false)
            .build()
            .flatten()
            .filter(|entry| entry.file_type().is_some_and(|kind| kind.is_file()))
            .filter_map(|entry| relative(&self.0, entry.path()))
            .collect();
        files.sort_unstable();
        files
    }

    fn read(&self, path: &str) -> Option<Arc<str>> {
        let path = self.0.join(path);
        if path.metadata().ok()?.len() > MAX_FILE_BYTES {
            return None;
        }
        std::fs::read_to_string(path).ok().map(Arc::from)
    }
}

fn relative(root: &Path, path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path.strip_prefix(root).ok()?.iter().map(|part| part.to_str()).collect();
    Some(parts?.join("/"))
}

/// Files in memory.
#[derive(Debug, Clone, Default)]
pub struct Memory(BTreeMap<String, Arc<str>>);

impl Memory {
    pub fn new<P: Into<String>, T: AsRef<str>>(files: impl IntoIterator<Item = (P, T)>) -> Self {
        Self(files.into_iter().map(|(path, text)| (path.into(), Arc::from(text.as_ref()))).collect())
    }

    pub fn insert(&mut self, path: impl Into<String>, text: impl AsRef<str>) {
        self.0.insert(path.into(), Arc::from(text.as_ref()));
    }

    pub fn remove(&mut self, path: &str) {
        self.0.remove(path);
    }
}

impl Source for Memory {
    fn files(&self) -> Vec<String> {
        self.0.keys().cloned().collect()
    }

    fn read(&self, path: &str) -> Option<Arc<str>> {
        self.0.get(path).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_lists_its_files_without_the_ignored_ones() {
        let root = tempfile::tempdir().unwrap();
        for (path, text) in [(".gitignore", "cache/\n"), ("src/a.py", "x = 1\n"), ("cache/b.py", "y = 1\n")] {
            let path = root.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::write(root.path().join("picture.bin"), [0xff, 0xfe, 0x00]).unwrap();

        let folder = Folder::open(root.path()).unwrap();
        assert_eq!(folder.files(), ["picture.bin", "src/a.py"]);
        assert_eq!(folder.read("src/a.py").as_deref(), Some("x = 1\n"));
        assert_eq!(folder.read("picture.bin"), None);
        assert_eq!(folder.read("missing.py"), None);
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        assert!(Folder::open("/no/such/folder").is_err());
    }
}
