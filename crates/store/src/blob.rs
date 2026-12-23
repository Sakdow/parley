use crate::limits;
use anyhow::{Context as _, Result, bail};
use protocol::{Blob, Timestamp};
use std::{
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

/// Long outputs and images. A file has the hash of its content as its name, so the same output is stored one time.
#[derive(Debug, Clone)]
pub struct Blobs {
    folder: PathBuf,
}

impl Blobs {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into() }
    }

    /// `hash` comes from a window, so it cannot name another file of the disk.
    fn path(&self, hash: &str) -> Result<PathBuf> {
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            bail!("{hash} is not the name of an output");
        }
        Ok(self.folder.join(&hash[..2]).join(hash))
    }

    /// A short text stays in the object. A long one goes to a file and the object keeps the start.
    #[tracing::instrument(skip_all, fields(bytes = text.len()))]
    pub fn keep(&self, text: &str) -> Result<Blob> {
        if text.len() <= limits::BLOB_HEAD_BYTES {
            return Ok(Blob::inline(text));
        }
        let stored = &text[..text.floor_char_boundary(limits::BLOB_BYTES)];
        let hash = self.write(stored.as_bytes())?;
        Ok(Blob {
            head: text[..text.floor_char_boundary(limits::BLOB_HEAD_BYTES)].to_string(),
            bytes: text.len() as u64,
            hash: Some(hash),
            cut: text.len() > limits::BLOB_BYTES,
            images: Box::default(),
        })
    }

    /// Returns the hash of the image, or `None` if it is too large.
    #[tracing::instrument(skip_all, fields(bytes = image.len()))]
    pub fn keep_image(&self, image: &[u8]) -> Result<Option<String>> {
        if image.len() > limits::IMAGE_BYTES {
            return Ok(None);
        }
        self.write(image).map(Some)
    }

    fn write(&self, bytes: &[u8]) -> Result<String> {
        let hash = blake3::hash(bytes).to_hex().to_string();
        let path = self.path(&hash)?;
        if !path.exists() {
            let folder = path.parent().context("a blob has a folder")?;
            fs::create_dir_all(folder)?;
            let part = folder.join(format!("{hash}.{}.part", std::process::id()));
            fs::File::create(&part)?.write_all(bytes)?;
            fs::rename(&part, &path)?;
        }
        Ok(hash)
    }

    pub fn read(&self, hash: &str) -> Result<String> {
        fs::read_to_string(self.path(hash)?).context("this output is older than its limit and the app deleted it")
    }

    /// The file of an image and its bytes.
    pub fn read_image(&self, hash: &str) -> Result<(PathBuf, Vec<u8>)> {
        let path = self.path(hash)?;
        let bytes = fs::read(&path).context("this image is older than its limit and the app deleted it")?;
        Ok((path, bytes))
    }

    /// Deletes the outputs that are older than `age`. Returns the number of files.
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
