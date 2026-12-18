//! Searches in the files of the repositories. A repository is a pair of its id and its root folder.
//!
//! - [`grep`] finds a text and [`replace`] replaces it.
//! - [`FileIndex`] knows the paths of a repository. [`find_files`] finds a file in several indexes from some letters.
//! - [`fuzzy`] ranks any list of names with the same rules.
//! - [`Watcher`] tells which paths changed. Give them to [`FileIndex::update`].
//!
//! All of them obey the ignore rules of Git. A repository inside another one, such as a submodule, is not a part of it:
//! add it with its own id.

mod fuzzy;
mod gitdir;
mod grep;
mod index;
mod parallel;
mod pattern;
mod replace;
mod walk;
mod watch;

pub use fuzzy::{Match, fuzzy};
pub use grep::grep;
pub use index::{FileIndex, find_files};
pub use pattern::Error;
pub use replace::{Replaced, replace};
pub use watch::{Event, WatchOptions, Watcher};

use protocol::RepoId;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The id of a repository and its root folder.
pub type RepoRoot = (RepoId, PathBuf);

/// Stops a search from another thread. All the clones share one state.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}
