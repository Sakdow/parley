use serde::{Deserialize, Serialize};
use std::{fmt, path::Path, sync::Arc};

/// Makes identifiers. The engine uses `random`, a test uses `sequence` to get the same ids on each run.
#[derive(Debug)]
pub enum IdGen {
    Random,
    Sequence(u32),
}

impl IdGen {
    pub fn random() -> Self {
        Self::Random
    }

    pub fn sequence() -> Self {
        Self::Sequence(0)
    }

    #[allow(clippy::should_implement_trait, reason = "the type of the identifier is the choice of the caller")]
    pub fn next<T: Id>(&mut self) -> T {
        T::from_string(match self {
            Self::Random => format!("{}_{}", T::PREFIX, uuid::Uuid::now_v7().simple()),
            Self::Sequence(last) => {
                *last += 1;
                format!("{}_{last}", T::PREFIX)
            }
        })
    }
}

pub trait Id {
    const PREFIX: &'static str;
    fn from_string(value: String) -> Self;
}

macro_rules! ids {
    ($($name:ident $prefix:literal),* $(,)?) => {$(
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(from = "String", into = "String")]
        pub struct $name(Arc<str>);

        impl $name {
            pub fn new() -> Self {
                IdGen::random().next()
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl Id for $name {
            const PREFIX: &'static str = $prefix;
            fn from_string(value: String) -> Self {
                Self(value.into())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value.into())
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.into())
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0.to_string()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}

ids! {
    WorkspaceId "ws",
    RepoId "repo",
    ThreadId "th",
    TurnId "tu",
    StepId "st",
    DecisionId "de",
    PullId "pr",
    MessageId "rm",
    CheckpointId "cp",
    DeliveryId "dl",
    CommandId "cmd",
    FaultId "fault",
    RequestId "rq",
    PostId "post",
    TicketId "tk",
    WorkId "wk",
    TodoId "todo",
}

/// A repository can have a second folder: the worktree of one thread. The two have different files, so each one has its
/// own identifier.
const WORKTREE: char = '~';

impl RepoId {
    pub fn in_worktree(&self, thread: &ThreadId) -> Self {
        format!("{}{WORKTREE}{thread}", self.base()).into()
    }

    /// The repository without the worktree. `Repo::id` is always this one.
    pub fn base(&self) -> Self {
        match self.0.split_once(WORKTREE) {
            Some((base, _)) => base.into(),
            None => self.clone(),
        }
    }

    pub fn worktree(&self) -> Option<ThreadId> {
        self.0.split_once(WORKTREE).filter(|(_, thread)| !thread.starts_with('/')).map(|(_, thread)| thread.into())
    }

    /// A worktree where no thread works has its folder in place of a thread.
    pub fn in_folder(&self, folder: &Path) -> Self {
        format!("{}{WORKTREE}{}", self.base(), folder.display()).into()
    }

    pub fn folder(&self) -> Option<&Path> {
        self.0.split_once(WORKTREE).map(|(_, folder)| Path::new(folder)).filter(|folder| folder.is_absolute())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worktree_knows_its_repository_and_its_thread() {
        let repo = RepoId::from("repo_1");
        let worktree = repo.in_worktree(&"th_2".into());
        assert_eq!((worktree.base(), worktree.worktree()), (repo.clone(), Some("th_2".into())));
        assert_eq!((repo.base(), repo.worktree()), (repo.clone(), None));
        assert_eq!(worktree.in_worktree(&"th_3".into()).base(), repo);
        assert_eq!(worktree.folder(), None);
    }

    #[test]
    fn a_worktree_without_a_thread_knows_its_folder() {
        let repo = RepoId::from("repo_1");
        let copy = repo.in_folder(Path::new("/work/~nodes"));
        assert_eq!((copy.base(), copy.folder(), copy.worktree()), (repo, Some(Path::new("/work/~nodes")), None));
    }
}
