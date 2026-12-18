use super::Event;
use super::disk::{Disk, Full};
use crate::gitdir::GitDir;
use crate::walk::{self, GITIGNORE, Rules};
use crate::{Cancel, parallel};
use protocol::RepoId;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// With more paths than this number, an event gives their folders.
const MANY: usize = 1_000;
/// A polled repository uses at most one part of this number of the time of the thread.
const POLL_SHARE: u32 = 20;

const STATE: [&str; 8] =
    ["HEAD", "index", "packed-refs", "MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"];
/// The other references, such as the checkpoints of the engine, do not change the status.
const REFERENCES: [&str; 5] = ["refs/heads", "refs/remotes", "refs/tags", "refs/stash", "reftable"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Content,
    Entry,
    Gone,
}

type Stamp = (Option<SystemTime>, u64);

#[derive(Default, PartialEq)]
struct Snapshot {
    files: HashMap<String, Stamp>,
    git: HashMap<PathBuf, Stamp>,
}

struct Poll {
    seen: Snapshot,
    next: Instant,
}

pub(super) struct Repo {
    pub id: RepoId,
    pub root: PathBuf,
    git: Option<GitDir>,
    /// The watched folders, with the rules inside each one.
    folders: HashMap<String, Rules>,
    git_folders: Vec<PathBuf>,
    paths: BTreeSet<String>,
    git_changed: bool,
    /// The set of the folders to watch is out of date.
    stale: bool,
    poll_delay: Duration,
    poll: Option<Poll>,
}

impl Repo {
    pub fn new(id: RepoId, root: PathBuf, disk: &mut Disk, poll_delay: Duration) -> Self {
        let git = GitDir::find(&root);
        let mut repo = Self {
            id,
            root,
            git,
            folders: HashMap::new(),
            git_folders: Vec::new(),
            paths: BTreeSet::new(),
            git_changed: false,
            stale: false,
            poll_delay,
            poll: None,
        };
        if repo.watch(disk).is_err() {
            repo.start_poll(disk);
        }
        repo
    }

    pub fn release(&mut self, disk: &mut Disk) {
        disk.release(self.folders.drain().map(|(folder, _)| self.root.join(folder)));
        disk.release(self.git_folders.drain(..));
    }

    pub fn next_poll(&self) -> Option<Instant> {
        self.poll.as_ref().map(|poll| poll.next)
    }

    pub fn has_changes(&self) -> bool {
        self.git_changed || !self.paths.is_empty()
    }

    /// The events of this repository are lost, so all of it can be different.
    pub fn forget(&mut self) {
        self.stale = true;
        self.git_changed = true;
        self.paths.insert(String::new());
    }

    /// Returns `true` if the path is a part of the state of Git.
    pub fn git_change(&mut self, path: &Path) -> bool {
        let Some(git) = &self.git else { return false };
        let is_state = path.strip_prefix(&git.own).is_ok_and(|path| STATE.iter().any(|name| path.starts_with(name)));
        let is_shared = path
            .strip_prefix(&git.common)
            .is_ok_and(|path| path == Path::new("packed-refs") || REFERENCES.iter().any(|name| path.starts_with(name)));
        if !is_state && !is_shared || path.extension().is_some_and(|extension| extension == "lock") {
            return false;
        }
        self.git_changed = true;
        // A branch with a slash in its name makes a folder.
        self.stale |= is_shared && path.is_dir() && !self.git_folders.iter().any(|folder| folder == path);
        true
    }

    /// Adds a path of the files. `disk` follows the folders that appear and disappear.
    pub fn change(&mut self, path: &Path, change: Change, disk: &mut Disk) {
        let Some(name) = path.strip_prefix(&self.root).ok().and_then(Path::to_str) else { return };
        if name.is_empty() {
            if change == Change::Gone {
                self.forget();
            }
            return;
        }
        if change == Change::Content && self.paths.contains(name) {
            return;
        }
        let (folder, last) = walk::split(name);
        let Some(rules) = self.folders.get(folder) else { return };
        let is_folder = path.symlink_metadata().is_ok_and(|metadata| metadata.is_dir());
        if last == ".git" || rules.ignore(path, is_folder || self.folders.contains_key(name)) {
            return;
        }
        let rules = rules.clone();

        if change == Change::Gone && self.folders.contains_key(name) {
            let gone: Vec<String> =
                self.folders.keys().filter(|folder| *folder == name || walk::is_below(folder, name)).cloned().collect();
            for folder in &gone {
                self.folders.remove(folder);
            }
            disk.release(gone.iter().map(|folder| self.root.join(folder)));
        }
        if change != Change::Content && is_folder && !self.folders.contains_key(name) {
            if walk::is_repository(path) {
                return;
            }
            if self.watch_folder(name.to_owned(), rules.enter(path), disk).is_err() {
                self.start_poll(disk);
            }
        }
        self.stale |= last == GITIGNORE;
        self.paths.insert(name.to_owned());
    }

    /// Ends the batch. The folders to watch are correct before the event leaves, so its receiver misses no file.
    pub fn take_event(&mut self, disk: &mut Disk) -> Option<Event> {
        if !self.has_changes() {
            return None;
        }
        if std::mem::take(&mut self.stale) && self.poll.is_none() {
            let folders = std::mem::take(&mut self.folders);
            let git_folders = std::mem::take(&mut self.git_folders);
            let result = self.watch(disk);
            disk.release(folders.into_keys().map(|folder| self.root.join(folder)));
            disk.release(git_folders);
            if result.is_err() {
                self.start_poll(disk);
            }
        }
        Some(Event {
            repo: self.id.clone(),
            paths: shorten(std::mem::take(&mut self.paths), MANY),
            git: std::mem::take(&mut self.git_changed),
        })
    }

    pub fn poll(&mut self) {
        let start = Instant::now();
        let new = self.snapshot();
        let Some(poll) = &mut self.poll else { return };
        let old = std::mem::replace(&mut poll.seen, new);
        poll.next = start + self.poll_delay.max(start.elapsed() * POLL_SHARE);
        let new = &poll.seen;
        let changed = new.files.iter().filter(|(path, stamp)| old.files.get(*path) != Some(stamp));
        let gone = old.files.keys().filter(|path| !new.files.contains_key(*path));
        self.paths.extend(changed.map(|(path, _)| path).chain(gone).cloned());
        self.git_changed |= old.git != new.git;
    }

    fn watch(&mut self, disk: &mut Disk) -> Result<(), Full> {
        let Some(rules) = Rules::inside(&self.root, "") else { return Ok(()) };
        self.git_folders = self.git_folders();
        disk.watch(self.git_folders.clone())?;
        self.watch_folder(String::new(), rules, disk)
    }

    /// Watches each level before it reads it, so a folder that appears in between is not lost.
    fn watch_folder(&mut self, folder: String, rules: Rules, disk: &mut Disk) -> Result<(), Full> {
        let mut level = vec![(folder, rules)];
        while !level.is_empty() {
            self.folders.extend(level.iter().cloned());
            disk.watch(level.iter().map(|(folder, _)| self.root.join(folder)))?;
            let root = &self.root;
            let below = parallel::map(
                &level,
                || false,
                || (),
                |_, (folder, rules)| Some(walk::list(root, folder, rules).folders),
            );
            level = below.into_iter().flat_map(|(_, folders)| folders).collect();
        }
        Ok(())
    }

    fn git_folders(&self) -> Vec<PathBuf> {
        let Some(git) = &self.git else { return Vec::new() };
        let mut folders = BTreeSet::from([git.own.clone(), git.common.clone(), git.common.join("refs")]);
        let mut left: Vec<PathBuf> = REFERENCES.iter().map(|name| git.common.join(name)).collect();
        while let Some(folder) = left.pop() {
            if folder.is_dir() {
                left.extend(entries(&folder));
                folders.insert(folder);
            }
        }
        folders.retain(|folder| folder.is_dir());
        folders.into_iter().collect()
    }

    fn start_poll(&mut self, disk: &mut Disk) {
        self.release(disk);
        let seen = self.snapshot();
        self.poll = Some(Poll { seen, next: Instant::now() + self.poll_delay });
        tracing::warn!(
            repo = %self.id,
            seconds = self.poll_delay.as_secs(),
            "The limit of watched folders is reached, so the repository is polled. Increase fs.inotify.max_user_watches."
        );
    }

    fn snapshot(&self) -> Snapshot {
        let listings = walk::walk(&self.root, "", &Cancel::default());
        let files: Vec<String> =
            listings.into_iter().flat_map(|listing| [listing.files, listing.links]).flatten().collect();
        let stamps = parallel::map(&files, || false, || (), |_, path| stamp(&self.root.join(path)));
        let files = stamps.into_iter().map(|(index, stamp)| (files[index].clone(), stamp)).collect();

        let state = self.git.iter().flat_map(|git| STATE.map(|name| git.own.join(name)));
        let shared = self.git.iter().flat_map(|git| {
            let names = self.git_folders().into_iter().filter(|folder| *folder != git.own && *folder != git.common);
            names.flat_map(|folder| entries(&folder)).chain([git.common.join("packed-refs")])
        });
        let git = state.chain(shared).filter_map(|path| Some((path.clone(), stamp(&path)?))).collect();
        Snapshot { files, git }
    }
}

fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path())
}

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = path.metadata().ok()?;
    Some((metadata.modified().ok(), metadata.len()))
}

/// Removes the paths that a folder of the list covers. If there are too many, it gives their folders, as deep as possible.
fn shorten(paths: BTreeSet<String>, max: usize) -> Vec<String> {
    let covered = |path: &str| {
        paths.contains("") && !path.is_empty() || path.match_indices('/').any(|(end, _)| paths.contains(&path[..end]))
    };
    let mut kept: BTreeSet<&str> = paths.iter().map(String::as_str).filter(|path| !covered(path)).collect();
    let mut depth = kept.iter().map(|path| path.matches('/').count()).max().unwrap_or(0);
    while kept.len() > max {
        let cut = |path: &str| path.match_indices('/').nth(depth.saturating_sub(1)).map(|(end, _)| end);
        kept = match depth {
            0 => BTreeSet::from([""]),
            _ => kept.into_iter().map(|path| cut(path).map_or(path, |end| &path[..end])).collect(),
        };
        depth = depth.saturating_sub(1);
    }
    kept.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn short(paths: &[&str], max: usize) -> Vec<String> {
        shorten(paths.iter().map(|path| path.to_string()).collect(), max)
    }

    #[test]
    fn a_folder_covers_its_paths() {
        assert_eq!(short(&["a", "a-b", "a/b", "a/b/c", "b/c"], 10), ["a", "a-b", "b/c"]);
        assert_eq!(short(&["", "a", "b/c"], 10), [""]);
        assert!(short(&[], 10).is_empty());
    }

    #[test]
    fn many_paths_become_their_folders() {
        assert_eq!(short(&["a/b/1", "a/b/2", "a/c/1", "x"], 3), ["a/b", "a/c", "x"]);
        assert_eq!(short(&["a/b/1", "a/b/2", "a/c/1", "x"], 2), ["a", "x"]);
        assert_eq!(short(&["1", "2", "3"], 2), [""]);
        assert_eq!(short(&["a/1", "b/1", "c/1"], 2), [""]);
    }

    #[test]
    fn git_state_and_noise() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_owned();
        std::fs::create_dir_all(root.join(".git/refs/heads/feature")).unwrap();
        let mut disk = Disk::new(100, |_| {});
        let mut repo = Repo::new("r".into(), root.clone(), &mut disk, Duration::from_secs(9));
        let mut is_state = |path: &str| repo.git_change(&root.join(path));
        for path in [".git/HEAD", ".git/index", ".git/packed-refs", ".git/refs/heads/a/b", ".git/rebase-merge/done"] {
            assert!(is_state(path), "{path}");
        }
        for path in
            [".git/index.lock", ".git/config", ".git/objects/aa", ".git/refs/other/1", ".git", "HEAD", "a/index"]
        {
            assert!(!is_state(path), "{path}");
        }
    }
}
