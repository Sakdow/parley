mod disk;
mod repo;

use crate::RepoRoot;
use anyhow::{Context, Result};
use disk::Disk;
use notify::event::{EventKind, ModifyKind, RenameMode};
use protocol::RepoId;
use repo::{Change, Repo};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// What changed in a repository during one batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub repo: RepoId,
    /// From the root of the repository. A path can be a folder, and then all that is below it can be different. The empty
    /// path is the root. An ignored path is absent.
    pub paths: Vec<String>,
    /// `HEAD`, the index or a reference changed, so the status is different.
    pub git: bool,
}

#[derive(Debug, Clone)]
pub struct WatchOptions {
    /// The time between the first change and the event that has it.
    pub batch: Duration,
    /// The time between two reads of a repository that has too many folders for the system.
    pub poll: Duration,
    /// The maximum number of folders to watch, for all the repositories.
    pub folders: usize,
}

impl Default for WatchOptions {
    fn default() -> Self {
        Self { batch: Duration::from_millis(100), poll: Duration::from_secs(3), folders: disk::fair_limit() }
    }
}

/// Watches repositories from one thread. A drop stops it.
#[derive(Debug)]
pub struct Watcher {
    messages: Sender<Message>,
}

enum Message {
    Disk(notify::Result<notify::Event>),
    Add(RepoRoot, Sender<()>),
    Remove(RepoId),
    Polled(Sender<Vec<RepoId>>),
    Stop,
}

impl Watcher {
    /// `on_event` runs on the thread of the watcher.
    pub fn new(on_event: impl Fn(Event) + Send + 'static) -> Result<Self> {
        Self::with_options(WatchOptions::default(), on_event)
    }

    pub fn with_options(options: WatchOptions, on_event: impl Fn(Event) + Send + 'static) -> Result<Self> {
        let (messages, received) = channel();
        let disk = Disk::new(options.folders, {
            let messages = messages.clone();
            move |event| drop(messages.send(Message::Disk(event)))
        });
        let worker = Worker { disk, repos: Vec::new(), options, on_event, flush: None };
        std::thread::Builder::new()
            .name("watcher".into())
            .spawn(move || worker.run(&received))
            .context("The thread of the file watcher did not start.")?;
        Ok(Self { messages })
    }

    /// Watches a repository. When it returns, no later change is lost. It reads all the folders, so it can take some
    /// milliseconds. If the id is known, the new root replaces the old one.
    #[tracing::instrument(skip_all)]
    pub fn add(&self, repo: RepoId, root: &Path) -> Result<()> {
        let (ready, wait) = channel();
        let lost = "The file watcher stopped. Start the engine again.";
        self.messages.send(Message::Add((repo, root.to_owned()), ready)).ok().context(lost)?;
        wait.recv().context(lost)
    }

    pub fn remove(&self, repo: &RepoId) {
        let _ = self.messages.send(Message::Remove(repo.clone()));
    }

    /// The repositories that the watcher reads again and again, because the system has no free watch for them.
    pub fn polled(&self) -> Vec<RepoId> {
        let (send, wait) = channel();
        let _ = self.messages.send(Message::Polled(send));
        wait.recv().unwrap_or_default()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.messages.send(Message::Stop);
    }
}

struct Worker<F> {
    disk: Disk,
    repos: Vec<Repo>,
    options: WatchOptions,
    on_event: F,
    /// When the current batch ends.
    flush: Option<Instant>,
}

impl<F: Fn(Event)> Worker<F> {
    fn run(mut self, messages: &Receiver<Message>) {
        loop {
            let next = self.repos.iter().filter_map(Repo::next_poll).chain(self.flush).min();
            let message = match next {
                Some(at) => messages.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match message {
                Ok(Message::Disk(Ok(event))) => self.change(&event),
                Ok(Message::Disk(Err(error))) => tracing::warn!(%error, "The file watcher missed a change."),
                Ok(Message::Add((id, root), ready)) => {
                    self.remove(&id);
                    self.repos.push(Repo::new(id, root, &mut self.disk, self.options.poll));
                    let _ = ready.send(());
                }
                Ok(Message::Remove(id)) => self.remove(&id),
                Ok(Message::Polled(send)) => {
                    let polled = self.repos.iter().filter(|repo| repo.next_poll().is_some());
                    let _ = send.send(polled.map(|repo| repo.id.clone()).collect());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }

            let now = Instant::now();
            for repo in &mut self.repos {
                if repo.next_poll().is_some_and(|at| at <= now) {
                    repo.poll();
                    self.flush = Some(now);
                }
            }
            if self.flush.is_some_and(|at| at <= now) {
                self.flush = None;
                self.repos.iter_mut().filter_map(|repo| repo.take_event(&mut self.disk)).for_each(&self.on_event);
            }
        }
    }

    fn remove(&mut self, id: &RepoId) {
        if let Some(position) = self.repos.iter().position(|repo| repo.id == *id) {
            self.repos.swap_remove(position).release(&mut self.disk);
        }
    }

    fn change(&mut self, event: &notify::Event) {
        if event.need_rescan() {
            tracing::warn!("The system dropped some file events. All the repositories are read again.");
            self.repos.iter_mut().for_each(Repo::forget);
        }
        let change = match event.kind {
            EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_)) => Change::Content,
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From)) => Change::Gone,
            _ => Change::Entry,
        };
        for path in &event.paths {
            let mut git = false;
            for repo in &mut self.repos {
                git |= repo.git_change(path);
            }
            let inner = self.repos.iter_mut().filter(|repo| path.starts_with(&repo.root));
            if !git && let Some(repo) = inner.max_by_key(|repo| repo.root.as_os_str().len()) {
                repo.change(path, change, &mut self.disk);
            }
        }
        if self.flush.is_none() && self.repos.iter().any(Repo::has_changes) {
            self.flush = Some(Instant::now() + self.options.batch);
        }
    }
}
