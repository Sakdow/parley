use crate::{
    Repo,
    error::{Error, Result},
    limits::{CHECKPOINT_FILE_BYTES, CHECKPOINT_TOTAL_BYTES},
    run::{items, lossy},
    status::{self, Kind},
    temp_index::TempIndex,
    tree,
};
use protocol::{FileDiff, FileStatus, Timestamp};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    ffi::{OsStr, OsString},
    fs, io,
    os::unix::{self, ffi::OsStrExt},
    path::{Path, PathBuf},
};

/// The saved states of the files of one working tree. Each one is a commit under a hidden reference.
///
/// The index, the stash, the branches and the ignored files never change.
pub struct Checkpoints<'a> {
    repo: &'a Repo,
    prefix: &'a str,
    sizes: Sizes,
    only: Option<HashSet<String>>,
}

/// What one checkpoint can save, in bytes.
#[derive(Debug, Clone, Copy)]
pub struct Sizes {
    /// A larger file stays out.
    pub file: u64,
    /// All the changed files. The largest files stay out first.
    pub total: u64,
}

impl<'a> Checkpoints<'a> {
    #[must_use]
    pub fn with_sizes(self, sizes: Sizes) -> Self {
        Self { sizes, ..self }
    }

    /// A restore changes only these files.
    pub fn only(self, paths: HashSet<String>) -> Self {
        Self { only: Some(paths), ..self }
    }
}

impl Default for Sizes {
    fn default() -> Self {
        Self { file: CHECKPOINT_FILE_BYTES, total: CHECKPOINT_TOTAL_BYTES }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveReport {
    /// The commit that holds the files.
    pub commit: String,
    pub files: u32,
    pub skipped: Vec<Skipped>,
}

/// A changed file that is not in the checkpoint. A restore leaves it as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub path: String,
    pub bytes: u64,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    TooLarge,
    /// The other changed files already fill the checkpoint.
    OverBudget,
    Unreadable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    /// What the restore does: it creates, changes or deletes the file.
    pub status: FileStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestorePreview {
    pub files: Vec<FileChange>,
    pub skipped: Vec<Skipped>,
    /// `HEAD` is on another commit. The restore changes the files and leaves the new commits.
    pub head_moved: bool,
}

/// The message of the commit of a checkpoint.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Note {
    files: u32,
    skipped: Vec<Skipped>,
}

struct Saved {
    commit: String,
    head: Option<String>,
    note: Note,
}

/// The work of a restore. The index holds the files of the checkpoint.
struct Plan {
    saved: Saved,
    index: TempIndex,
    write: Vec<Vec<u8>>,
    delete: Vec<Vec<u8>>,
    files: Vec<FileChange>,
}

impl Repo {
    /// `prefix` is a folder of references, for example `refs/checkpoints`.
    pub fn checkpoints<'a>(&'a self, prefix: &'a str) -> Checkpoints<'a> {
        Checkpoints { repo: self, prefix: prefix.trim_end_matches('/'), sizes: Sizes::default(), only: None }
    }
}

impl Checkpoints<'_> {
    /// Saves the files on the disk, new files included. If `id` exists, it stays as it is, so a retry is safe.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name(), files, skipped))]
    pub fn save(&self, id: &str) -> Result<SaveReport> {
        let reference = self.reference(id)?;
        if let Some(saved) = self.find(id)? {
            return Ok(SaveReport { commit: saved.commit, files: saved.note.files, skipped: saved.note.skipped });
        }
        let index = self.repo.temp_index()?;
        let output = self.repo.read("status").index(&index).args(status::FLAGS).arg("--no-renames").bytes()?;
        let (paths, skipped) = self.choose(&status::parse(&output));
        if !paths.is_empty() {
            self.repo
                .write("update-index")
                .index(&index)
                .args(["--add", "--remove", "--replace", "-z", "--stdin"])
                .input(joined(&paths))
                .done()?;
        }
        let note = Note { files: paths.len() as u32, skipped };
        let tree = self.repo.write("write-tree").index(&index).text()?;
        let commit = self.commit(&tree, &note)?;
        self.repo.write("update-ref").args([&reference, &commit]).done()?;
        let span = tracing::Span::current();
        span.record("files", note.files);
        span.record("skipped", note.skipped.len());
        Ok(SaveReport { commit, files: note.files, skipped: note.skipped })
    }

    /// The changed files to save and the changed files that stay out.
    fn choose(&self, report: &status::Report) -> (Vec<Vec<u8>>, Vec<Skipped>) {
        let mut paths = Vec::new();
        let mut skipped = Vec::new();
        let mut sized = BTreeSet::new();
        for entry in report.changes() {
            if entry.kind == Kind::Tracked && entry.work == b'.' {
                continue;
            }
            let path = self.repo.root.join(os_path(entry.path));
            let mut skip = |bytes, reason| skipped.push(Skipped { path: lossy(entry.path), bytes, reason });
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() && meta.len() > self.sizes.file => {
                    skip(meta.len(), SkipReason::TooLarge);
                }
                Ok(meta) if meta.is_file() && fs::File::open(&path).is_err() => {
                    skip(meta.len(), SkipReason::Unreadable);
                }
                Ok(meta) if meta.is_file() => {
                    sized.insert((meta.len(), entry.path));
                }
                _ => paths.push(entry.path.to_vec()),
            }
        }
        let mut total = 0;
        for (bytes, path) in sized {
            total += bytes;
            if total > self.sizes.total {
                skipped.push(Skipped { path: lossy(path), bytes, reason: SkipReason::OverBudget });
            } else {
                paths.push(path.to_vec());
            }
        }
        skipped.sort_by(|a, b| a.path.cmp(&b.path));
        (paths, skipped)
    }

    /// The parent is `HEAD`, so [`Checkpoints::size`] counts only what the checkpoint adds.
    fn commit(&self, tree: &str, note: &Note) -> Result<String> {
        let parent = self.repo.head()?;
        let message = serde_json::to_vec(note).map_err(|error| Error::io("write the checkpoint")(error.into()))?;
        self.repo
            .write("commit-tree")
            .arg(tree)
            .args(parent.iter().flat_map(|parent| ["-p", parent.as_str()]))
            .env("GIT_AUTHOR_NAME", "checkpoint")
            .env("GIT_AUTHOR_EMAIL", "checkpoint@localhost")
            .env("GIT_COMMITTER_NAME", "checkpoint")
            .env("GIT_COMMITTER_EMAIL", "checkpoint@localhost")
            .input(message)
            .text()
    }

    /// The files that a restore changes, the changes of the user included. It changes nothing.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name()))]
    pub fn preview(&self, id: &str) -> Result<RestorePreview> {
        let plan = self.plan(id)?;
        let head_moved = self.repo.head()? != plan.saved.head;
        Ok(RestorePreview { files: plan.files, skipped: plan.saved.note.skipped, head_moved })
    }

    /// Puts the files back, and deletes the files that did not exist. The list is what [`Checkpoints::preview`] gives.
    ///
    /// All the content is written next to the repository first, so a damaged checkpoint changes no file.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name(), files))]
    pub fn restore(&self, id: &str) -> Result<Vec<FileChange>> {
        let plan = self.plan(id)?;
        tracing::Span::current().record("files", plan.files.len());
        self.make_sure_nothing_blocks(&plan)?;
        let staging = tempfile::Builder::new()
            .prefix("restore-")
            .tempdir_in(self.repo.git_dir()?)
            .map_err(Error::io("make a temporary folder"))?;
        self.write_files(&plan.index, &plan.write, staging.path()).map_err(|error| incomplete(id, error))?;
        for path in &plan.delete {
            let file = self.repo.root.join(os_path(path));
            match fs::remove_file(&file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(Error::io(format!("delete `{}`", lossy(path)))(error));
                }
                _ => self.remove_empty_parents(&file),
            }
        }
        for path in &plan.write {
            let (from, to) = (staging.path().join(os_path(path)), self.repo.root.join(os_path(path)));
            place(&from, &to).map_err(Error::io(format!("write `{}`", lossy(path))))?;
        }
        Ok(plan.files)
    }

    /// The changes of the files since the checkpoint. A file that the checkpoint skipped is not in the list.
    ///
    /// A pull or another branch brings commits that are older than the checkpoint, or that come from a remote. They are
    /// not work of the thread, so their files count only for what differs from the last commit.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name()))]
    pub fn changes_since(&self, id: &str, paths: Option<&[String]>) -> Result<Vec<FileDiff>> {
        let saved = self.find(id)?.ok_or_else(|| Error::NoCheckpoint { id: id.into() })?;
        let mut files = self.repo.working_diff(Some(&saved.commit), paths)?;
        files.retain(|file| !saved.note.skipped.iter().any(|skipped| skipped.path == file.path));
        let brought = self.brought(&saved)?;
        if brought.is_empty() {
            return Ok(files);
        }
        let is_brought = |file: &FileDiff| file.old_path.iter().chain([&file.path]).all(|path| brought.contains(path));
        let (from_elsewhere, mut files): (Vec<_>, Vec<_>) = files.into_iter().partition(is_brought);
        if !from_elsewhere.is_empty() {
            let since_head = self.repo.working_diff(Some("HEAD"), paths)?;
            files.extend(since_head.into_iter().filter(|file| brought.contains(&file.path)));
            files.sort_by(|a, b| a.path.cmp(&b.path));
        }
        Ok(files)
    }

    /// The files of the commits that `HEAD` gained or lost since the checkpoint and that the thread did not make. A file
    /// that a commit of the thread changes too stays out.
    fn brought(&self, saved: &Saved) -> Result<HashSet<String>> {
        let (Some(old), Some(new)) = (&saved.head, self.repo.head()?) else { return Ok(HashSet::new()) };
        if *old == new {
            return Ok(HashSet::new());
        }
        let at = self.repo.read("show").args(["--no-patch", "--format=%ct", &saved.commit]).text()?;
        let (since, moves) = (format!("--since={at}"), format!("{old}...{new}"));
        let named = |what: &[&str]| -> Result<HashSet<String>> {
            let log = self.repo.read("log").args(["--format=", "--name-only", "--no-renames", "-z"]);
            let names = log.args(what).bytes()?;
            let names = names.split(|byte| *byte == 0).map(|name| lossy(name).trim().to_string());
            Ok(names.filter(|name| !name.is_empty()).collect())
        };
        // `-c` gives the files of a merge that differ from all its parents, such as a conflict that the thread solves.
        let mut own = vec!["-c", &since, &moves];
        let log = self.repo.read("log").args(["-g", "--format=%H %gs", &since, "HEAD", "--branches"]).text()?;
        // Without a log of the references, all the newer commits count as work of the thread.
        if !log.is_empty() {
            own.extend(["--not", "--remotes"]);
        }
        let mut own = named(&own)?;
        // The last commit before the checkpoint can have the same second.
        let made: HashSet<&str> = log.lines().filter_map(made_here).filter(|commit| commit != old).collect();
        if !made.is_empty() {
            own.extend(named(&["-c", "--no-walk"].into_iter().chain(made).collect::<Vec<_>>())?);
        }
        let mut brought = named(&["--no-merges", &moves])?;
        brought.retain(|name| !own.contains(name));
        Ok(brought)
    }

    /// One hunk of the changes since the checkpoint, as [`Repo::hunk_patch`] gives it. A rename needs both its paths.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name()))]
    pub fn hunk(&self, id: &str, paths: &[String], new_start: u32) -> Result<Vec<u8>> {
        let saved = self.find(id)?.ok_or_else(|| Error::NoCheckpoint { id: id.into() })?;
        self.repo.hunk_patch(&saved.commit, paths, new_start)
    }

    /// The identifiers and the dates, the oldest first.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name()))]
    pub fn list(&self) -> Result<Vec<(String, Timestamp)>> {
        let output = self
            .repo
            .read("for-each-ref")
            .args(["--sort=committerdate", "--format=%(committerdate:unix) %(refname)", &format!("{}/", self.prefix)])
            .text()?;
        Ok(output
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(at, name)| {
                let id = name.strip_prefix(self.prefix)?.strip_prefix('/')?;
                Some((id.into(), Timestamp::from_secs(at.parse().ok()?)))
            })
            .collect())
    }

    /// Deletes the checkpoints that are not in `keep` and gives their identifiers. Git frees the space later, when it
    /// cleans the repository.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name(), deleted))]
    pub fn prune(&self, keep: &HashSet<String>) -> Result<Vec<String>> {
        let deleted: Vec<_> = self.list()?.into_iter().map(|(id, _)| id).filter(|id| !keep.contains(id)).collect();
        tracing::Span::current().record("deleted", deleted.len());
        if !deleted.is_empty() {
            let commands: String = deleted.iter().map(|id| format!("delete {}/{id}\n", self.prefix)).collect();
            self.repo.write("update-ref").arg("--stdin").input(commands).done()?;
            // The checkpoints are gone already, so a failure to clean is not a failure to prune.
            self.repo.write("gc").args(["--auto", "--quiet"]).run()?;
        }
        Ok(deleted)
    }

    /// The bytes on the disk that only the checkpoints use.
    #[tracing::instrument(skip_all, fields(repo = %self.repo.name()))]
    pub fn size(&self) -> Result<u64> {
        let size = self
            .repo
            .read("rev-list")
            .args(["--objects", "--disk-usage", &format!("--glob={}/*", self.prefix)])
            .args(["--not", &format!("--exclude={}/*", self.prefix), "--all"])
            .text()?;
        Ok(size.parse().unwrap_or(0))
    }

    fn reference(&self, id: &str) -> Result<String> {
        let allowed = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        if id.is_empty() || !id.chars().all(allowed) {
            return Err(Error::NoCheckpoint { id: id.into() });
        }
        Ok(format!("{}/{id}", self.prefix))
    }

    fn find(&self, id: &str) -> Result<Option<Saved>> {
        let output = self
            .repo
            .read("for-each-ref")
            .args(["--format=%(objectname)%00%(parent)%00%(contents:subject)", &self.reference(id)?])
            .text()
            .map_err(|error| incomplete(id, error))?;
        let mut fields = output.splitn(3, '\0');
        let (Some(commit), Some(parent), Some(note)) = (fields.next(), fields.next(), fields.next()) else {
            return Ok(None);
        };
        let note = serde_json::from_str(note)
            .map_err(|error| Error::IncompleteCheckpoint { id: id.into(), output: error.to_string() })?;
        Ok(Some(Saved { commit: commit.into(), head: Some(parent.into()).filter(|p: &String| !p.is_empty()), note }))
    }

    fn plan(&self, id: &str) -> Result<Plan> {
        let saved = self.find(id)?.ok_or_else(|| Error::NoCheckpoint { id: id.into() })?;
        let tree = format!("{}^{{tree}}", saved.commit);
        self.repo
            .read("rev-list")
            .args(["--objects", "--quiet", &tree])
            .done()
            .map_err(|error| incomplete(id, error))?;

        let index = self.repo.temp_index()?;
        self.repo.write("read-tree").index(&index).args(["--reset", &saved.commit]).done()?;
        let output = self
            .repo
            .read("status")
            .index(&index)
            .args(["--porcelain=v2", "-z", "--untracked-files=all", "--no-renames", "--ignore-submodules=all"])
            .bytes()?;
        let mut plan = Plan { saved, index, write: Vec::new(), delete: Vec::new(), files: Vec::new() };
        let skipped: HashSet<_> = plan.saved.note.skipped.iter().map(|file| file.path.clone()).collect();
        for entry in status::parse(&output).changes() {
            let status = match (entry.kind, entry.work) {
                (Kind::Untracked, _) => FileStatus::Deleted,
                (_, b'.') => continue,
                (_, b'D') => FileStatus::Added,
                _ => FileStatus::Modified,
            };
            let path = lossy(entry.path);
            if skipped.contains(&path) {
                continue;
            }
            let list = if status == FileStatus::Deleted { &mut plan.delete } else { &mut plan.write };
            list.push(entry.path.to_vec());
            plan.files.push(FileChange { path, status });
        }
        self.keep_files_ignored_before(&mut plan)?;
        if let Some(only) = &self.only {
            plan.write.retain(|path| only.contains(&lossy(path)));
            plan.delete.retain(|path| only.contains(&lossy(path)));
            plan.files.retain(|file| only.contains(&file.path));
        }
        plan.files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(plan)
    }

    /// If a turn removes a line of `.gitignore`, the files that it hid look new. They are older than the checkpoint and
    /// nothing saved them, so the ignore rules of the checkpoint decide.
    fn keep_files_ignored_before(&self, plan: &mut Plan) -> Result<()> {
        let is_rules = |path: &str| path == ".gitignore" || path.ends_with("/.gitignore");
        if plan.delete.is_empty() || !plan.files.iter().any(|file| is_rules(&file.path)) {
            return Ok(());
        }
        let folder = plan.index.folder("rules")?;
        let listed = self.repo.read("ls-files").index(&plan.index).args(["-z", "--cached"]).bytes()?;
        let rules: Vec<_> = items(&listed).filter(|path| is_rules(&lossy(path))).map(<[u8]>::to_vec).collect();
        self.write_files(&plan.index, &rules, &folder)?;
        let git_dir = fs::canonicalize(self.repo.git_dir()?).map_err(Error::io("read the folder of Git"))?;
        let call = self
            .repo
            .git
            .read(&folder, "check-ignore")
            .env("GIT_DIR", &git_dir)
            .env("GIT_WORK_TREE", &folder)
            .arg("--no-index");
        let ignored = tree::ignored(call, plan.delete.iter().map(Vec::as_slice))?;
        plan.delete.retain(|path| !ignored.contains(path));
        let names: HashSet<_> = ignored.iter().map(|path| lossy(path)).collect();
        plan.files.retain(|file| file.status != FileStatus::Deleted || !names.contains(&file.path));
        Ok(())
    }

    /// Writes files of the index under another folder.
    fn write_files(&self, index: &TempIndex, paths: &[Vec<u8>], folder: &Path) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut prefix = OsString::from("--prefix=");
        prefix.push(folder);
        prefix.push("/");
        let call = self.repo.write("checkout-index").index(index).arg(prefix).args(["-z", "--stdin"]);
        call.input(joined(paths)).done()
    }

    /// A folder with ignored files cannot become a file again, and a link must not lead the restore elsewhere.
    fn make_sure_nothing_blocks(&self, plan: &Plan) -> Result<()> {
        let deleted: HashSet<PathBuf> = plan.delete.iter().map(|path| os_path(path).to_path_buf()).collect();
        for path in &plan.write {
            let path = os_path(path);
            let blocked = || Error::Blocked { path: path.to_string_lossy().into_owned() };
            for parent in path.ancestors().skip(1).filter(|parent| !parent.as_os_str().is_empty()) {
                let meta = fs::symlink_metadata(self.repo.root.join(parent));
                if meta.is_ok_and(|meta| !meta.is_dir()) && !deleted.contains(parent) {
                    return Err(blocked());
                }
            }
            let file = self.repo.root.join(path);
            if fs::symlink_metadata(&file).is_ok_and(|meta| meta.is_dir()) && !self.becomes_empty(path, &deleted) {
                return Err(blocked());
            }
        }
        Ok(())
    }

    fn becomes_empty(&self, folder: &Path, deleted: &HashSet<PathBuf>) -> bool {
        let Ok(entries) = fs::read_dir(self.repo.root.join(folder)) else { return false };
        entries.filter_map(std::result::Result::ok).all(|entry| {
            let path = folder.join(entry.file_name());
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => self.becomes_empty(&path, deleted),
                _ => deleted.contains(&path),
            }
        })
    }

    fn remove_empty_parents(&self, file: &Path) {
        for folder in file.ancestors().skip(1).take_while(|folder| *folder != self.repo.root) {
            if fs::remove_dir(folder).is_err() {
                return;
            }
        }
    }
}

/// The commit of a line of the log of the references, if the line tells that this repository made it. A pull, a merge or
/// a checkout only moves to a commit.
fn made_here(line: &str) -> Option<&str> {
    let (commit, did) = line.split_once(' ')?;
    let action = did.split(':').next()?;
    let makes = ["commit", "cherry-pick", "revert", "am"].iter().any(|verb| action.split(' ').next() == Some(verb));
    let replays =
        ["(pick)", "(continue)", "(reword)", "(edit)", "(squash)", "(fixup)"].iter().any(|step| action.ends_with(step));
    (makes || replays).then_some(commit)
}

fn incomplete(id: &str, error: Error) -> Error {
    match error {
        Error::Failed { output, .. } => Error::IncompleteCheckpoint { id: id.into(), output },
        other => other,
    }
}

/// Moves a file or a link. The folder of Git can be on another disk, and then it copies.
fn place(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::symlink_metadata(to).is_ok_and(|meta| meta.is_dir()) {
        remove_empty_folders(to)?;
    }
    match fs::rename(from, to) {
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            if fs::symlink_metadata(to).is_ok() {
                fs::remove_file(to)?;
            }
            if fs::symlink_metadata(from)?.is_symlink() {
                unix::fs::symlink(fs::read_link(from)?, to)
            } else {
                fs::copy(from, to).map(drop)
            }
        }
        other => other,
    }
}

/// Fails on a folder with a file.
fn remove_empty_folders(folder: &Path) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        remove_empty_folders(&entry?.path())?;
    }
    fs::remove_dir(folder)
}

fn joined(paths: &[Vec<u8>]) -> Vec<u8> {
    let mut input = paths.join(&0);
    input.push(0);
    input
}

fn os_path(path: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    #[test]
    fn a_file_moves_to_another_disk() {
        let (here, there) = (tempfile::tempdir().unwrap(), tempfile::tempdir_in("/dev/shm"));
        let Some(there) = there.ok().filter(|there| device(there.path()) != device(here.path())) else {
            println!("skipped: this computer has no second disk for the test");
            return;
        };
        let (from, to) = (here.path().join("from"), there.path().join("deep/to"));
        fs::write(&from, "new").unwrap();
        fs::set_permissions(&from, fs::Permissions::from_mode(0o755)).unwrap();
        place(&from, &to).unwrap();
        fs::write(&from, "newer").unwrap();
        place(&from, &to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "newer");
        assert_eq!(to.metadata().unwrap().permissions().mode() & 0o100, 0o100);

        let link = here.path().join("link");
        unix::fs::symlink("target", &link).unwrap();
        place(&link, &to).unwrap();
        assert_eq!(fs::read_link(&to).unwrap(), Path::new("target"));
    }

    fn device(path: &Path) -> u64 {
        path.metadata().unwrap().dev()
    }

    #[test]
    fn a_file_replaces_folders_only_if_they_are_empty() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        fs::write(&from, "x").unwrap();
        fs::create_dir_all(to.join("a/b")).unwrap();
        fs::write(to.join("a/b/precious"), "x").unwrap();
        assert!(place(&from, &to).is_err());
        assert!(to.join("a/b/precious").exists());
        fs::remove_file(to.join("a/b/precious")).unwrap();
        place(&from, &to).unwrap();
        assert!(to.is_file());
    }
}
