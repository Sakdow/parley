use notify::event::EventKindMask;
use notify::{Config, ErrorKind, PathOp, RecommendedWatcher, Watcher};
use std::collections::HashMap;
use std::path::PathBuf;

/// FSEvents watches a tree with one stream. Inotify watches one folder at a time.
const WHOLE_TREE: bool = cfg!(target_os = "macos");

/// The system has no free watch.
#[derive(Debug)]
pub(super) struct Full;

/// The watches of the system, with a count of their users: two worktrees share the references of one repository.
pub(super) struct Disk {
    native: Option<RecommendedWatcher>,
    watched: HashMap<PathBuf, usize>,
    limit: usize,
}

/// Half of the watches of the user, because the other programs need some.
pub(super) fn fair_limit() -> usize {
    let text = std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches").unwrap_or_default();
    text.trim().parse().map_or(65_536, |limit: usize| limit / 2)
}

impl Disk {
    pub fn new(limit: usize, on_event: impl Fn(notify::Result<notify::Event>) + Send + 'static) -> Self {
        // The reads of the app itself would fill the queue, so the access events stay in the kernel.
        let config = Config::default().with_event_kinds(EventKindMask::CORE).with_follow_symlinks(false);
        let native = RecommendedWatcher::new(on_event, config)
            .inspect_err(
                |error| tracing::warn!(%error, "The system gave no file watcher. The repositories are polled."),
            )
            .ok();
        Self { native, watched: HashMap::new(), limit }
    }

    /// After an error, some of the folders are watched. The caller releases all of them.
    pub fn watch(&mut self, folders: impl IntoIterator<Item = PathBuf>) -> Result<(), Full> {
        let Some(native) = &mut self.native else { return Err(Full) };
        let mut new = Vec::new();
        for folder in folders {
            if WHOLE_TREE && self.watched.keys().any(|watched| *watched != folder && folder.starts_with(watched)) {
                continue;
            }
            let users = self.watched.entry(folder.clone()).or_default();
            *users += 1;
            if *users == 1 {
                new.push(if WHOLE_TREE {
                    PathOp::watch_recursive(folder)
                } else {
                    PathOp::watch_non_recursive(folder)
                });
            }
        }
        if self.watched.len() > self.limit {
            return Err(Full);
        }
        while !new.is_empty() {
            match native.update_paths(new) {
                Ok(()) => break,
                Err(error) if matches!(error.source.kind, ErrorKind::MaxFilesWatch) => return Err(Full),
                // A folder can disappear before its watch.
                Err(error) => new = error.remaining,
            }
        }
        Ok(())
    }

    pub fn release(&mut self, folders: impl IntoIterator<Item = PathBuf>) {
        let mut old = Vec::new();
        for folder in folders {
            let Some(users) = self.watched.get_mut(&folder) else { continue };
            *users -= 1;
            if *users == 0 {
                self.watched.remove(&folder);
                old.push(PathOp::unwatch(folder));
            }
        }
        let Some(native) = &mut self.native else { return };
        while !old.is_empty() {
            // The kernel itself removes the watch of a deleted folder.
            old = native.update_paths(old).err().map(|error| error.remaining).unwrap_or_default();
        }
    }
}
