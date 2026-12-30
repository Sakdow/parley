//! What the thread changed in its repositories. The explorer, the diff and the header read the same copy.
//! The list holds what the last turn changed, what is not committed, or everything since the thread began.

use crate::client::{Ask as _, News};
use protocol::{CheckpointId, FileDiff, Live, Query, Refusal, Reply, RepoChanges, RepoId, ThreadId};
use std::time::Duration;
use ui::prelude::*;

/// A turn of Claude writes many files. One question is enough for all of them.
const PAUSE: Duration = Duration::from_millis(120);
/// The turns that a folder reads to find the last one that changed files.
const TURNS: u32 = 20;

/// How far back the list goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    /// What the last turn that changed files did, since its checkpoint.
    Turn,
    /// What is not committed yet.
    Commit,
    /// What changed since the thread began, committed or not.
    Start,
    /// What changed since the checkpoint of `Changes::from`.
    Point,
}

pub struct Changes {
    thread: Option<ThreadId>,
    /// The folder whose change the list has. Without it, the list has all the repositories of the thread.
    copy: Option<RepoId>,
    pub since: Since,
    /// The checkpoint of the turn of `Since::Turn`, when the thread has one.
    pub turn: Option<CheckpointId>,
    from: Option<CheckpointId>,
    pub repos: Vec<RepoChanges>,
    /// The first answer came.
    pub loaded: bool,
    pub refusal: Option<Refusal>,
    asking: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Changes {
    pub fn new(thread: Option<ThreadId>, repos: Vec<RepoId>, cx: &mut App) -> Entity<Self> {
        Self::make(thread, None, repos, cx)
    }

    /// The change of one folder of a repository. The thread that works there gives the turn.
    pub fn of_copy(thread: Option<ThreadId>, copy: RepoId, cx: &mut App) -> Entity<Self> {
        let changes = Self::make(thread.clone(), Some(copy.clone()), vec![copy], cx);
        if let Some(thread) = thread {
            changes.update(cx, |changes, cx| changes.keep(&thread, cx));
        }
        changes
    }

    /// Only a page of the thread keeps its turns in memory. Here the list needs the last one.
    fn keep(&mut self, thread: &ThreadId, cx: &mut Context<Self>) {
        let (client, id) = (cx.client(), thread.clone());
        client.update(cx, |client, _| client.show(&id));
        self._subscriptions.push(cx.on_release(move |_, cx| client.update(cx, |client, _| client.hide(&id))));
        if cx.replica().open.contains_key(thread) {
            return;
        }
        let page = cx.ask(Query::Thread { thread: thread.clone(), before: None, limit: TURNS });
        cx.spawn(async move |this, cx| {
            let _ = page.await;
            let _ = this.update(cx, |this, cx| {
                this.find_turn(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn make(thread: Option<ThreadId>, copy: Option<RepoId>, repos: Vec<RepoId>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let mut this = Self {
                loaded: thread.is_none() && copy.is_none(),
                thread,
                copy,
                since: Since::Start,
                turn: None,
                from: None,
                repos: Vec::new(),
                refusal: None,
                asking: Task::ready(()),
                _subscriptions: vec![cx.subscribe(&client, move |this: &mut Self, _, news, cx| match news {
                    News::Loaded => this.load(Duration::ZERO, cx),
                    News::Live(live) => {
                        if let Live::FilesChanged { repo, .. } = &**live
                            && repos.contains(repo)
                        {
                            this.load(PAUSE, cx);
                        }
                    }
                    _ => {}
                })],
            };
            this.load(Duration::ZERO, cx);
            this
        })
    }

    pub fn load(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.find_turn(cx);
        let Some(query) = self.query() else {
            if self.since == Since::Turn {
                self.repos.clear();
                self.loaded = true;
                cx.notify();
            }
            return;
        };
        self.asking = cx.spawn(async move |this, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            let Ok(answer) = this.update(cx, |_, cx| cx.ask(query)) else { return };
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Changes(mut repos)) => {
                        this.refusal = None;
                        if let Some(copy) = &this.copy {
                            repos.retain(|changes| changes.repo == *copy);
                        }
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

    fn find_turn(&mut self, cx: &App) {
        let open = self.thread.as_ref().and_then(|thread| cx.replica().open.get(thread));
        self.turn = open.and_then(|open| open.changes_turn()?.checkpoint.clone());
    }

    /// `None` without a folder or a turn to read.
    fn query(&self) -> Option<Query> {
        let of = |all: bool| match (&self.copy, &self.thread) {
            (Some(copy), _) => Some(Query::CopyChanges { copy: copy.clone(), all }),
            (None, Some(thread)) if all => Some(Query::AllChanges { thread: thread.clone() }),
            (None, Some(thread)) => Some(Query::Changes { thread: thread.clone() }),
            (None, None) => None,
        };
        let since = |checkpoint: &Option<CheckpointId>| Some(Query::ChangesSince { checkpoint: checkpoint.clone()? });
        match self.since {
            Since::Turn => since(&self.turn),
            Since::Commit => of(false),
            Since::Start => of(true),
            Since::Point => since(&self.from).or_else(|| of(true)),
        }
    }

    pub fn set_since(&mut self, since: Since, cx: &mut Context<Self>) {
        if self.since != since {
            self.since = since;
            self.load(Duration::ZERO, cx);
            cx.notify();
        }
    }

    /// Shows what changed since a checkpoint, or everything without one.
    pub fn set_from(&mut self, from: Option<CheckpointId>, cx: &mut Context<Self>) {
        let since = if from.is_some() { Since::Point } else { Since::Start };
        if (self.since, &self.from) != (since, &from) {
            (self.since, self.from) = (since, from);
            self.load(Duration::ZERO, cx);
            cx.notify();
        }
    }

    pub fn is_from_a_point(&self) -> bool {
        self.since == Since::Point
    }

    pub fn by_claude(&self, repo: &RepoId, path: &str) -> bool {
        self.repos.iter().any(|changes| changes.repo == *repo && changes.by_claude.iter().any(|file| file == path))
    }

    /// Who wrote the change of a file, if this is known.
    pub fn writer(&self, repo: &RepoId, path: &str) -> &'static str {
        if self.by_claude(repo, path) { "Claude" } else { "" }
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
