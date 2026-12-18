use crate::limits;
use anyhow::{Context as _, Result, bail};
use protocol::{Blob, Timestamp};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

/// Long outputs. A file has the hash of its content as its name, so the same output is stored one time.
#[derive(Debug, Clone)]
pub struct Blobs {
    folder: PathBuf,
}

impl Blobs {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    fn path(&self, hash: &str) -> PathBuf {
        self.folder.join(&hash[..2]).join(hash)
    }

    /// A short text stays in the object. A long one goes to a file and the object keeps the start.
    #[tracing::instrument(skip_all, fields(bytes = text.len()))]
    pub fn keep(&self, text: &str) -> Result<Blob> {
        if text.len() <= limits::BLOB_HEAD_BYTES {
            return Ok(Blob::inline(text));
        }
        let bytes = text.len() as u64;
        let cut = text.len() > limits::BLOB_BYTES;
        let stored = &text[..text.floor_char_boundary(limits::BLOB_BYTES)];
        let hash = blake3::hash(stored.as_bytes()).to_hex().to_string();
        let path = self.path(&hash);
        if !path.exists() {
            let folder = path.parent().context("a blob has a folder")?;
            fs::create_dir_all(folder)?;
            let part = folder.join(format!("{hash}.{}.part", std::process::id()));
            fs::File::create(&part)?.write_all(stored.as_bytes())?;
            fs::rename(&part, &path)?;
        }
        let head = text[..text.floor_char_boundary(limits::BLOB_HEAD_BYTES)].to_string();
        Ok(Blob { head, bytes, hash: Some(hash), cut })
    }

    pub fn read(&self, hash: &str) -> Result<String> {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("{hash} is not the name of an output");
        }
        fs::read_to_string(self.path(hash)).context("this output is older than its limit and the app deleted it")
    }

    /// Deletes the outputs that are too old. Returns the number of files.
    /// Deletes the outputs that are older than `age`.
    pub fn purge(&self, now: Timestamp, age: Duration) -> Result<usize> {
        let limit = UNIX_EPOCH + Duration::from_millis((now - age).0.max(0) as u64);
        let mut count = 0;
        for file in files(&self.folder) {
            if fs::metadata(&file)?.modified()? < limit {
                fs::remove_file(&file)?;
                count += 1;
            }
        }
        Ok(count)
    }

    pub fn size(&self) -> u64 {
        files(&self.folder).filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum()
    }
}

fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let entries =
        |path: &Path| fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    entries(folder).into_iter().flat_map(move |sub| entries(&sub)).filter(|p| p.is_file())
}
