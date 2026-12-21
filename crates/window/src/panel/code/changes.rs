//! What the thread changed in its repositories. The explorer, the diff and the header read the same copy.
//! The list holds what the last turn changed, what is not committed, or everything since the thread began.

use crate::client::{Ask as _, News};
use protocol::{CheckpointId, FileDiff, Live, Query, Refusal, Reply, RepoChanges, RepoId, ThreadId};
use std::time::Duration;
use ui::prelude::*;

/// A turn of Claude writes many files. One question is enough for all of them.
const PAUSE: Duration = Duration::from_millis(120);

/// How far back the list goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Since {
    /// What the last turn that changed files did, since its checkpoint.
    Turn,
    /// What is not committed yet.
    #[default]
    Commit,
    /// What changed since the thread began, committed or not.
    Start,
}

pub struct Changes {
    thread: Option<ThreadId>,
    pub since: Since,
    /// The checkpoint of the turn of `Since::Turn`, when the thread has one.
    pub turn: Option<CheckpointId>,
    pub repos: Vec<RepoChanges>,
    /// The first answer came.
    pub loaded: bool,
    pub refusal: Option<Refusal>,
    asking: Task<()>,
    _news: Subscription,
}

impl Changes {
    pub fn new(thread: Option<ThreadId>, repos: Vec<RepoId>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let mut this = Self {
                loaded: thread.is_none(),
                thread,
                since: Since::Commit,
                turn: None,
                repos: Vec::new(),
                refusal: None,
                asking: Task::ready(()),
                _news: cx.subscribe(&client, move |this: &mut Self, _, news, cx| match news {
                    News::Loaded => this.load(Duration::ZERO, cx),
                    News::Live(live) => {
                        if let Live::FilesChanged { repo, .. } = &**live
                            && repos.contains(repo)
                        {
                            this.load(PAUSE, cx);
                        }
                    }
                    _ => {}
                }),
            };
            this.load(Duration::ZERO, cx);
            this
        })
    }

    pub fn load(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.clone() else { return };
        self.turn = cx.replica().open.get(&thread).and_then(|open| open.changes_turn()?.checkpoint.clone());
        let query = match (self.since, self.turn.clone()) {
            (Since::Turn, Some(checkpoint)) => Query::ChangesSince { checkpoint },
            (Since::Turn, None) => {
                self.repos.clear();
                self.loaded = true;
                cx.notify();
                return;
            }
            (Since::Commit, _) => Query::Changes { thread },
            (Since::Start, _) => Query::AllChanges { thread },
        };
        self.asking = cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let Ok(answer) = this.update(cx, |_, cx| cx.ask(query)) else { return };
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Changes(repos)) => {
                        this.refusal = None;
                        if this.loaded && this.repos == repos {
                            return;
                        }
                        this.repos = repos;
                    }
                    Ok(_) => return,
                    Err(refusal) => this.refusal = Some(refusal),
                }
                this.loaded = true;
                cx.notify();
            });
        });
    }

    pub fn set_since(&mut self, since: Since, cx: &mut Context<Self>) {
        if self.since != since {
            self.since = since;
            self.load(Duration::ZERO, cx);
            cx.notify();
        }
    }

    pub fn by_claude(&self, repo: &RepoId, path: &str) -> bool {
        self.repos.iter().any(|changes| changes.repo == *repo && changes.by_claude.iter().any(|file| file == path))
    }

    pub fn files(&self) -> impl Iterator<Item = (&RepoId, &FileDiff)> {
        self.repos.iter().flat_map(|changes| changes.files.iter().map(move |file| (&changes.repo, file)))
    }

    pub fn file(&self, repo: &RepoId, path: &str) -> Option<&FileDiff> {
        self.files().find(|(other, file)| *other == repo && file.path == path).map(|(_, file)| file)
    }

    /// The number of files, then of added and of removed lines.
    pub fn size(&self) -> (usize, u32, u32) {
        self.files().fold((0, 0, 0), |(files, added, removed), (_, file)| {
            (files + 1, added + file.added, removed + file.removed)
        })
    }

    pub fn branch(&self) -> Option<&str> {
        self.repos.iter().find_map(|changes| changes.branch.as_deref())
    }
}
