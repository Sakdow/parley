//! Pull requests: the watch of the forge, their commits in the local clones, their map and the send of a review.

mod disk;
mod map;

pub use disk::on_disk;
pub use map::{diff, map};

use crate::{Engine, Shared, blocking, failed, files::replace, not_found, notify};
use core_logic::{Fact, PullNotice};
use protocol::*;
use review::{
    Forge, ForgeError, PullAt, anchor,
    send::{self, Attempt, Payload, SendError},
    token::{Token, TokenStore},
    watch::{self, NoticeKind, PollOptions},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::Notify;

/// The keyring can keep the token under the name of the folders that `link::take_folders` moves.
/// The page of a pull request shows this number of commits and counts the others.
const COMMITS: usize = 10;
const OTHER_SERVICE: &str = "ide-forge";
const MIN_POLL: Duration = Duration::from_secs(15);
const MAX_PAUSE: Duration = Duration::from_secs(10 * 60);
/// The date of a pull request does not move when a remark is resolved, so some polls read everything.
const FULL_POLL: u32 = 10;

type Diff = Arc<Vec<FileDiff>>;

pub struct Desk {
    folder: PathBuf,
    tokens: TokenStore,
    /// The base address and its client. A change of the settings or of the token removes it.
    client: tokio::sync::Mutex<Option<(String, Arc<dyn Forge>)>>,
    wake: Notify,
    cache: Arc<graph::Cache>,
    inner: Mutex<Inner>,
}

/// What the user asks Claude to do on a pull request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Asked {
    Remarks,
    Checks,
}

#[derive(Default)]
struct Inner {
    /// The pull requests whose work goes to Claude now. Each one takes seconds to read.
    leaving: HashSet<(PullId, Asked)>,
    /// The last work of each kind that Claude got on each pull request, and its turn.
    given: HashMap<(PullId, Asked), (TurnId, String)>,
    diffs: VecDeque<(String, Diff)>,
    maps: VecDeque<(String, Arc<ArchMap>)>,
}

/// The commits that the anchors of the messages belong to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Seen {
    base: String,
    head: String,
}

impl Seen {
    fn of(pull: &Pull) -> Self {
        Self { base: pull.base.sha.clone(), head: pull.head.sha.clone() }
    }
}

impl Desk {
    pub fn new(folder: &Path, token_file: bool) -> Self {
        let tokens = match token_file {
            true => TokenStore::file_only(folder),
            false => TokenStore::new(format!("{}-forge", link::FOLDER), folder).with_other(OTHER_SERVICE),
        };
        Self {
            folder: folder.join("pulls"),
            tokens,
            client: Default::default(),
            wake: Notify::new(),
            cache: Arc::default(),
            inner: Mutex::default(),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the next poll now.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// Runs `work`, or nothing when the same work on this pull request did not end yet: a double click asks one time.
    pub async fn once(
        &self,
        what: &(PullId, Asked),
        work: impl Future<Output = Result<(), Refusal>>,
    ) -> Result<(), Refusal> {
        if !self.inner().leaving.insert(what.clone()) {
            return Ok(());
        }
        let _leaving = Leaving(self, what);
        work.await
    }

    /// The turn that has this work on a pull request.
    pub fn given(&self, what: &(PullId, Asked), work: &str) -> Option<TurnId> {
        self.inner().given.get(what).filter(|(_, known)| known == work).map(|(turn, _)| turn.clone())
    }

    pub fn give(&self, what: (PullId, Asked), turn: TurnId, work: String) {
        self.inner().given.insert(what, (turn, work));
    }

    fn file(&self, pull: &PullId, kind: &str) -> PathBuf {
        self.folder.join(format!("{pull}.{kind}.json"))
    }

    fn load<T: DeserializeOwned>(&self, pull: &PullId, kind: &str) -> Option<T> {
        std::fs::read(self.file(pull, kind)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
    }

    fn store<T: Serialize>(&self, pull: &PullId, kind: &str, value: &T) -> Result<(), Refusal> {
        let bytes = serde_json::to_vec(value).map_err(failed)?;
        replace(&self.file(pull, kind), &bytes).map_err(failed)
    }

    fn forget(&self, pull: &PullId, kind: &str) {
        let _ = std::fs::remove_file(self.file(pull, kind));
    }
}

/// Takes the pull request out of `Inner::leaving`, also when the work stops in the middle.
struct Leaving<'a>(&'a Desk, &'a (PullId, Asked));

impl Drop for Leaving<'_> {
    fn drop(&mut self) {
        self.0.inner().leaving.remove(self.1);
    }
}

fn refused(error: ForgeError) -> Refusal {
    Refusal::new(error.code(), error.to_string())
}

fn not_configured(detail: &str) -> Refusal {
    Refusal::new(RefusalCode::NotConfigured, detail)
}

/// The client of the forge of the settings.
pub async fn client(engine: &Shared) -> Result<Arc<dyn Forge>, Refusal> {
    let url = engine.state().settings.forge.url.clone().filter(|url| !url.trim().is_empty());
    let url = url.ok_or_else(|| not_configured("write the address of the forge in the settings"))?;
    let mut client = engine.forge.client.lock().await;
    if let Some((known, client)) = &*client
        && *known == url
    {
        return Ok(client.clone());
    }
    let (engine, account) = (engine.clone(), url.clone());
    let token = blocking(move || engine.forge.tokens.read(&account)).await.map_err(failed)?;
    let (token, _) = token.ok_or_else(|| not_configured("add the token of the forge in the settings"))?;
    let new = review::connect(&url, &token).map_err(refused)?;
    *client = Some((url, new.clone()));
    Ok(new)
}

/// Keeps the token and makes sure that the forge accepts it. An empty token deletes the known one.
pub async fn store_token(engine: &Shared, token: &str) -> Result<(), Refusal> {
    let url = engine.state().settings.forge.url.clone();
    let url = url.ok_or_else(|| not_configured("write the address of the forge first"))?;
    let token = Token::new(token);
    let present = !token.is_empty();
    if present {
        let forge = review::connect(&url, &token).map_err(refused)?;
        match forge.me().await {
            // The computer can be offline. The next poll says it if the token is wrong.
            Ok(_) | Err(ForgeError::Offline(_)) => {}
            Err(error) => return Err(refused(error)),
        }
    }
    let shared = engine.clone();
    let stored = blocking(move || match present {
        true => shared.forge.tokens.write(&url, &token).map(drop),
        false => shared.forge.tokens.delete(&url),
    });
    stored.await.map_err(failed)?;
    *engine.forge.client.lock().await = None;
    engine.brain.told(Fact::TokenStored { present }).await?;
    engine.forge.wake();
    Ok(())
}

/// Asks the forge what is new until the engine stops.
pub async fn watch(engine: Shared) {
    let (mut round, mut failures) = (0u32, 0u32);
    let mut told = None;
    loop {
        let (poll, configured) = {
            let settings = &engine.state().settings.forge;
            (Duration::from_secs(settings.poll_secs.into()).max(MIN_POLL), settings.url.is_some() && settings.has_token)
        };
        if configured {
            let read = poll_once(&engine, round.is_multiple_of(FULL_POLL)).await;
            if engine.known.set_forge(read.as_ref().err().cloned(), Timestamp::now()) {
                engine.live(Live::Forge(engine.known.forge()));
            }
            match read {
                Ok(()) => {
                    (round, failures, told) = (round + 1, 0, None);
                }
                Err(refusal) => {
                    failures += 1;
                    tracing::info!(%refusal, failures, "the forge did not answer");
                    // A computer without a network is usual. The other errors need the user, one time.
                    if refusal.code != RefusalCode::Offline && told != Some(refusal.code) {
                        told = Some(refusal.code);
                        let part = refusal.code.name();
                        tracing::error!(code = "forge.poll", part, error = %refusal, "The forge did not answer");
                        engine.trouble(None, refusal);
                    }
                }
            }
        }
        let pause = (poll * 2u32.saturating_pow(failures.min(6))).min(MAX_PAUSE.max(poll));
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = engine.forge.wake.notified() => failures = 0,
        }
    }
}

#[tracing::instrument(name = "forge.poll", skip_all, fields(full))]
async fn poll_once(engine: &Shared, full: bool) -> Result<(), Refusal> {
    let forge = client(engine).await?;
    let (known, muted) = {
        let state = engine.state();
        (on_forge(&state.pulls, forge.base()), state.settings.forge.muted.clone())
    };
    let marker = engine.forge.folder.join("polled");
    // The first answer is the start of the count, so an old request does not make a notice.
    let known = (!known.is_empty() || marker.exists()).then_some(known);
    let poll = watch::poll(&*forge, known.as_deref(), PollOptions { muted: &muted, full }, Timestamp::now())
        .await
        .map_err(refused)?;
    for (at, error) in &poll.failed {
        tracing::info!(number = at.number, %error, "a pull request was not read");
    }
    let asked: Vec<PullId> = poll
        .notices
        .iter()
        .filter_map(|notice| match &notice.kind {
            NoticeKind::Requested { pull, .. } => Some(pull.clone()),
            _ => None,
        })
        .collect();
    for pull in poll.changed {
        let notice = asked.contains(&pull.id).then_some(PullNotice::Arrived);
        seen(engine, pull, notice).await?;
    }
    for notice in &poll.notices {
        if let NoticeKind::Remarks { pull, count } = &notice.kind {
            notify::remarks(engine, pull, *count).await;
        }
    }
    let missing: Vec<Pull> = engine.state().pulls.values().filter(|pull| pull.repo.is_none()).cloned().collect();
    for pull in missing.into_iter().filter(|pull| clone_of(engine, &pull.slug).is_some()) {
        seen(engine, pull, None).await?;
    }
    if !marker.exists()
        && let Err(error) = replace(&marker, b"")
    {
        tracing::warn!(%error, "the first poll was not written");
    }
    Ok(())
}

fn on_forge<'a>(pulls: impl IntoIterator<Item = (&'a PullId, &'a Pull)>, base: &str) -> Vec<Pull> {
    pulls.into_iter().map(|(_, pull)| pull).filter(|pull| pull.url.starts_with(base)).cloned().collect()
}

fn clone_of(engine: &Engine, slug: &str) -> Option<RepoId> {
    let state = engine.state();
    let same = |repo: &&Repo| repo.slug.as_ref().is_some_and(|known| known.eq_ignore_ascii_case(slug));
    state.repos.values().find(same).map(|repo| repo.id.clone())
}

/// Gives a pull request of the forge to the state. The user can write in the review during the poll, so the last review
/// always wins.
async fn seen(engine: &Shared, pull: Pull, notice: Option<PullNotice>) -> Result<(), Refusal> {
    let current = engine.state().pulls.get(&pull.id).cloned();
    let mut pull = review::merge_remote(current.as_ref(), pull);
    let closed = pull.state != PullState::Open;
    pull.repo = clone_of(engine, &pull.slug);
    let workspace = workspace_for(engine, pull.repo.as_ref());
    if closed && let Some(repo) = pull.repo.as_ref().and_then(|id| engine.repo(id).ok()) {
        let (git, number) = (engine.git.clone(), pull.number);
        // No commit came for a pull request that nobody reviewed, so an error here is usual.
        blocking(move || git.repo(&repo.path).forget_pull(number).ok()).await;
        engine.forge.forget(&pull.id, "seen");
    }
    engine.brain.told(Fact::PullSeen { pull, notice, workspace }).await
}

/// The workspace of the repository, or the last one that the user opened.
fn workspace_for(engine: &Engine, repo: Option<&RepoId>) -> Option<WorkspaceId> {
    let state = engine.state();
    let has = |workspace: &&Workspace| repo.is_some_and(|repo| workspace.repos.contains(repo));
    let owner = state.workspaces.values().filter(has).max_by_key(|workspace| workspace.opened_at);
    owner.or_else(|| state.workspaces.values().max_by_key(|w| w.opened_at)).map(|workspace| workspace.id.clone())
}

/// Adds the pull request of a link that the user pasted.
pub async fn find(engine: &Shared, url: &str) -> Result<PullId, Refusal> {
    let link = review::parse_link(url).map_err(refused)?;
    let forge = client(engine).await?;
    if !link.is_on(forge.base()) {
        let detail = format!("{} is not the forge of the settings", link.base);
        return Err(Refusal::new(RefusalCode::Invalid, detail));
    }
    let old = engine.state().pulls.get(&review::pull_id(forge.base(), &link.at)).cloned();
    let pull = watch::fetch(&*forge, &link.at, old.as_ref()).await.map_err(refused)?;
    let id = pull.id.clone();
    seen(engine, pull, None).await?;
    Ok(id)
}

/// The local clone of the pull request. A clone that the state does not have comes from the folders where the app
/// looks for repositories, and the state keeps it without a workspace.
async fn clone_for(engine: &Shared, pull: &Pull) -> Result<Repo, Refusal> {
    let known = |engine: &Shared| {
        pull.repo.clone().or_else(|| clone_of(engine, &pull.slug)).and_then(|id| engine.repo(&id).ok())
    };
    if let Some(repo) = known(engine) {
        return Ok(repo);
    }
    let roots = crate::queries::search_roots(engine);
    let (git, slug) = (engine.git.clone(), pull.slug.clone());
    let found = blocking(move || git.clones_of(&roots, &slug).into_iter().find_map(|path| git.open(&path).ok())).await;
    let Some(info) = found else {
        let detail = format!("no clone of {} in the folders where the app looks for repositories", pull.slug);
        return Err(Refusal::new(RefusalCode::NoClone, detail));
    };
    tracing::info!(slug = %pull.slug, path = %info.path.display(), "the clone of a pull request is found");
    engine.brain.told(Fact::CloneFound { repo: info.into_repo(RepoId::new(), None) }).await?;
    known(engine).ok_or_else(|| Refusal::new(RefusalCode::Failed, "the state did not keep the clone"))
}

/// Makes sure that the local clone has the two commits of the pull request.
pub async fn have_commits(engine: &Shared, pull: &PullId) -> Result<(Pull, Repo), Refusal> {
    let pull = engine.pull(pull)?;
    let repo = clone_for(engine, &pull).await?;
    if !repo.path.is_dir() {
        let detail = format!("the folder {} of the clone does not exist", repo.path.display());
        return Err(Refusal::new(RefusalCode::NotFound, detail));
    }
    let (git, head, base) = (engine.git.clone(), pull.head.clone(), pull.base.clone());
    let (number, path) = (pull.number, repo.path.clone());
    blocking(move || {
        let repo = git.repo(path);
        if repo.has_commit(&head.sha)? && repo.has_commit(&base.sha)? {
            return Ok(());
        }
        repo.fetch_pull(number, &head.sha, &base.branch).map(drop)
    })
    .await
    .map_err(|error: git::Error| failed(error))?;
    Ok((pull, repo))
}

/// The folder where Claude reads a pull request: a worktree of its clone on the head commit, without a branch. The
/// clone of the user keeps its branch and its files.
pub async fn review_folder(engine: &Shared, pull: &PullId) -> Result<PathBuf, Refusal> {
    let (pull, repo) = have_commits(engine, pull).await?;
    let name = crate::copies::review_name(&repo, &pull);
    let path = engine.options.folder.join("worktrees").join(repo.id.as_str()).join(name);
    let (git, head) = (engine.git.clone(), pull.head.sha.clone());
    let made = blocking(move || git.repo(&repo.path).detached_worktree(&path, &head).map(|tree| tree.path));
    made.await.map_err(failed)
}

/// A throwaway copy of a pull request where Claude changes and runs the code during a pass. Each pass gets a new one.
pub async fn copy(engine: &Shared, pull: &Pull, repo: &Repo) -> Result<PathBuf, Refusal> {
    let path = copy_path(engine, pull, repo);
    let (git, repo, head) = (engine.git.clone(), repo.clone(), pull.head.sha.clone());
    let made = blocking(move || {
        let clone = git.repo(&repo.path);
        clone.remove_worktree(&path, true)?;
        clone.detached_worktree(&path, &head).map(|tree| tree.path)
    });
    made.await.map_err(failed)
}

pub async fn drop_copy(engine: &Shared, id: &PullId) -> Result<(), Refusal> {
    let pull = engine.pull(id)?;
    let Some(repo) = pull.repo.as_ref().and_then(|repo| engine.repo(repo).ok()) else { return Ok(()) };
    let (git, path) = (engine.git.clone(), copy_path(engine, &pull, &repo));
    blocking(move || git.repo(&repo.path).remove_worktree(&path, true)).await.map_err(failed)
}

fn copy_path(engine: &Engine, pull: &Pull, repo: &Repo) -> PathBuf {
    let name = format!("{}-pr-{}", repo.name, pull.number);
    copies(engine).join(repo.id.as_str()).join(name)
}

/// The folder of the copies where the passes of the reviews change and run the code.
pub fn copies(engine: &Engine) -> PathBuf {
    engine.options.folder.join("copies")
}

/// Gets the commits of a pull request, then moves the messages that wait to the new place of their lines.
#[tracing::instrument(name = "forge.fetch", skip_all)]
pub async fn fetch(engine: &Shared, id: &PullId) -> Result<(), Refusal> {
    let got = have_commits(engine, id).await;
    let pull = engine.pull(id)?;
    let repo = got.as_ref().ok().map(|(_, repo)| repo.clone());
    follow(engine, &pull, repo).await?;
    engine.forge.store(id, "seen", &Seen::of(&pull))?;
    // The messages of the user need no clone, and only a conversation reads the commits.
    if pull.review.thread.is_none() { Ok(()) } else { got.map(drop) }
}

/// Without the old commits, for example after a forced push, the text of each line finds it.
async fn follow(engine: &Shared, pull: &Pull, repo: Option<Repo>) -> Result<(), Refusal> {
    // The forge has the lines of a review whose send started.
    let is_leaving = engine.forge.load::<Payload>(&pull.id, "send").is_some();
    let follows = |state: &MessageState| state.is_waiting() && !(is_leaving && *state == MessageState::Sending);
    let waiting: Vec<ReviewMessage> =
        engine.state().messages.values().filter(|m| m.pull == pull.id && follows(&m.state)).cloned().collect();
    if waiting.is_empty() {
        return Ok(());
    }
    let after = diff(engine, &pull.id).await?;
    let (git, now, seen) = (engine.git.clone(), Seen::of(pull), engine.forge.load::<Seen>(&pull.id, "seen"));
    let on = (now.base.clone(), now.head.clone());
    let moves = blocking(move || {
        let read = |old: &Seen| {
            let read = git.repo(&repo.as_ref()?.path).range_diff(&old.base, &old.head);
            read.inspect_err(|error| tracing::info!(%error, "the old commits of the messages are gone")).ok()
        };
        let mut moves = Vec::new();
        let mut known: Vec<(Option<Seen>, Vec<FileDiff>)> = Vec::new();
        for message in &waiting {
            let old = message.on.clone().map(|(base, head)| Seen { base, head }).or_else(|| seen.clone());
            if old.as_ref() == Some(&now) {
                moves.extend(checked(message, &after));
                continue;
            }
            if !known.iter().any(|(on, _)| *on == old) {
                known.push((old.clone(), old.as_ref().and_then(read).unwrap_or_default()));
            }
            let before = known.iter().find(|(on, _)| *on == old).map_or(&[][..], |(_, files)| files);
            moves.push(moved(message, before, &after));
        }
        moves
    });
    let moves = moves.await;
    if moves.is_empty() { Ok(()) } else { engine.brain.told(Fact::AnchorsMoved { moves, on }).await }
}

type Move = (MessageId, Option<Anchor>);

fn moved(message: &ReviewMessage, before: &[FileDiff], after: &[FileDiff]) -> Move {
    let anchor = match anchor::follow(&message.anchor, before, after) {
        anchor::Follow::Same => Some(message.anchor.clone()),
        anchor::Follow::Moved(anchor) => Some(anchor),
        anchor::Follow::Lost => None,
    };
    (message.id.clone(), anchor)
}

/// The window can show the lines from before a push when the user writes. `None` when the message is on its line, or on
/// one that the user unfolded: the difference does not have it.
fn checked(message: &ReviewMessage, now: &[FileDiff]) -> Option<Move> {
    let (id, anchor) = moved(message, &[], now);
    let is_same = anchor.as_ref() == Some(&message.anchor) && message.state != MessageState::Lost;
    let is_unfolded = anchor.is_none() && !anchor::has_line(&message.anchor, now);
    (!is_same && !is_unfolded).then_some((id, anchor))
}

/// The line where a point of Claude goes. A diff that the app cannot read refuses nothing.
pub async fn settle(engine: &Shared, id: &PullId, said: Anchor) -> Result<Anchor, String> {
    match diff(engine, id).await {
        Ok(diff) => anchor::settle(&said, &diff),
        Err(refusal) => {
            tracing::info!(%refusal, "a point is not checked against the diff");
            Ok(said)
        }
    }
}

/// The commits that the page of a pull request shows.
#[tracing::instrument(name = "forge.commits", skip_all)]
pub async fn shown_commits(engine: &Shared, id: &PullId) -> Result<PullCommits, Refusal> {
    let review::Commits { list, count } = commits(engine, &engine.pull(id)?, COMMITS).await?;
    let list = list.into_iter().map(|commit| PullCommit {
        title: commit.message.lines().next().unwrap_or_default().trim().to_string(),
        sha: commit.sha,
        author: commit.author,
        at: commit.at,
    });
    Ok(PullCommits { list: list.collect(), count: u32::try_from(count).unwrap_or(u32::MAX) })
}

pub async fn commits(engine: &Shared, pull: &Pull, max: usize) -> Result<review::Commits, Refusal> {
    client(engine).await?.commits(&PullAt::from(pull), max).await.map_err(refused)
}

/// Sends the review one time only, also after a crash in the middle.
#[tracing::instrument(name = "forge.send", skip_all, fields(messages = messages.len(), again))]
pub async fn send(engine: &Shared, id: &PullId, messages: &[MessageId], again: bool) -> Result<(), Refusal> {
    let (pull, chosen, settings) = {
        let state = engine.state();
        let pull = state.pulls.get(id).cloned().ok_or_else(|| not_found("this pull request is not known"))?;
        // A message whose line left the pull request during the delay stays here.
        let leaves = |message: &&ReviewMessage| message.state != MessageState::Lost;
        let chosen =
            messages.iter().filter_map(|id| state.messages.get(id)).filter(leaves).cloned().collect::<Vec<_>>();
        (pull, chosen, state.settings.review.clone())
    };
    let payload = send::plan(&pull, &chosen, pull.review.verdict, &pull.review.general, &settings)
        .map_err(|error| Refusal::new(RefusalCode::Invalid, error.to_string()))?;
    let last: Option<Payload> = engine.forge.load(id, "send");
    let attempt = if again || last.is_some() { Attempt::Again } else { Attempt::First };
    let forge = client(engine).await?;
    engine.forge.store(id, "send", &payload)?;
    match send::submit(&*forge, &payload, attempt).await {
        Ok(receipt) => {
            engine.forge.forget(id, "send");
            let sent = receipt.remarks.into_iter().map(|(message, remote)| (message, remote.unwrap_or(0))).collect();
            engine.brain.told(Fact::MessagesSent { pull: id.clone(), sent }).await
        }
        Err(error) => {
            if !matches!(error, SendError::Unsure(_)) {
                engine.forge.forget(id, "send");
            }
            Err(Refusal::new(RefusalCode::Failed, error.to_string()))
        }
    }
}

pub async fn take_back(engine: &Shared, id: &PullId, remote: u64) -> Result<(), Refusal> {
    let pull = engine.pull(id)?;
    let is_sent = |message: &ReviewMessage| {
        message.pull == *id && matches!(message.state, MessageState::Sent { remote: known, .. } if known == remote)
    };
    // The second click of a double click comes after the review left the forge.
    if !engine.state().messages.values().any(is_sent) {
        return Ok(());
    }
    let forge = client(engine).await?;
    let remotes = send::take_back(&*forge, &PullAt::from(&pull), remote).await.map_err(refused)?;
    if remotes.is_empty() {
        return Err(not_found("the forge does not have this message any more"));
    }
    engine.brain.told(Fact::TakenBack { pull: id.clone(), remotes }).await
}

/// Merges or closes the pull request, then reads it again. A refusal of the forge stays on the pull request, in words
/// that say what to do.
#[tracing::instrument(name = "forge.end", skip_all, fields(?how))]
pub async fn end(engine: &Shared, id: &PullId, how: EndHow) -> Result<(), Refusal> {
    let pull = engine.pull(id)?;
    let done = match client(engine).await {
        Ok(forge) => review::end(&*forge, &pull, how).await.map_err(|error| review::why_not(&error, &pull)),
        Err(refusal) => Err(refusal.detail),
    };
    match done {
        Ok(()) => {
            engine.brain.told(Fact::PullEnded { pull: id.clone(), how }).await?;
            engine.forge.wake();
            Ok(())
        }
        Err(reason) => {
            tracing::info!(%reason, "the forge did not end the pull request");
            engine.brain.told(Fact::EndFailed { pull: id.clone(), reason }).await
        }
    }
}

pub async fn ask_reviewer(engine: &Shared, id: &PullId, login: &str) -> Result<(), Refusal> {
    let pull = engine.pull(id)?;
    client(engine).await?.ask(&PullAt::from(&pull), login).await.map_err(refused)?;
    refresh(engine, id).await
}

/// Reads the pull request again, so Claude starts from the state of now. The messages that wait follow the new commits.
/// An error means that the facts are old: when only the commits do not come, [`have_commits`] says it.
#[tracing::instrument(name = "forge.refresh", skip_all)]
pub async fn refresh(engine: &Shared, id: &PullId) -> Result<(), Refusal> {
    let pull = engine.pull(id)?;
    let forge = client(engine).await?;
    let new = watch::fetch(&*forge, &PullAt::from(&pull), Some(&pull)).await.map_err(refused)?;
    let is_same = Seen::of(&new) == Seen::of(&pull);
    seen(engine, new, None).await?;
    if !is_same && let Err(refusal) = fetch(engine, id).await {
        tracing::info!(%refusal, "the new commits of a pull request did not come");
    }
    Ok(())
}

/// What people wrote on a pull request, for a page that shows it.
pub async fn talks(engine: &Shared, id: &PullId) -> Result<Vec<Talk>, Refusal> {
    let pull = engine.pull(id)?;
    let discussion = everything(engine, &pull).await?;
    if !discussion.unread.is_empty() {
        let parts = discussion.unread.iter().map(|(part, why)| format!("{part}: {why}"));
        let detail = format!("A part of the discussion is missing. {}", parts.collect::<Vec<_>>().join(" "));
        engine.trouble(None, Refusal::new(RefusalCode::Failed, detail));
    }
    Ok(discussion.shown(&pull.head.sha))
}

/// All that people wrote on a pull request, also on the one of someone else.
pub async fn everything(engine: &Shared, pull: &Pull) -> Result<review::Discussion, Refusal> {
    let forge = client(engine).await?;
    review::everything(&*forge, &PullAt::from(pull), pull.mine).await.map_err(refused)
}

pub async fn answer(engine: &Shared, id: &PullId, place: Option<&TalkPlace>, text: &str) -> Result<(), Refusal> {
    let pull = engine.pull(id)?;
    let forge = client(engine).await?;
    review::answer(&*forge, &PullAt::from(&pull), place, text, &pull.head.sha).await.map_err(refused)?;
    engine.forge.wake();
    Ok(())
}

/// What people wrote on a pull request that waits for the user.
pub async fn discussion(engine: &Shared, pull: &Pull) -> Result<review::Discussion, Refusal> {
    let forge = client(engine).await?;
    review::discussion(&*forge, &PullAt::from(pull), pull.mine).await.map_err(refused)
}

/// The work that a pull request of the user still needs, for Claude. `asks` for the message of the user that asks for it.
/// Without it, the text only says where the pull request is. `thread` keeps the logs and the files.
pub async fn treat(
    engine: &Shared,
    thread: Option<&ThreadId>,
    pull: &Pull,
    discussion: &review::Discussion,
    asks: bool,
) -> Result<String, Refusal> {
    let disk = match thread {
        Some(thread) => Some(on_disk(engine, thread, pull, Some(discussion)).await),
        None => None,
    };
    let values = review::prompt::treat(pull, discussion, disk.as_ref()).flag("ask", asks);
    engine.write(&prompts::TREAT, Some(&pull.slug), &values)
}

/// Opens a pull request for a branch that is on the forge. It gives the one that exists if there is one.
pub async fn open(engine: &Shared, slug: &str, new: &review::NewPull) -> Result<Pull, Refusal> {
    let forge = client(engine).await?;
    let pull = forge.open(slug, new).await.map_err(refused)?.pull;
    seen(engine, pull.clone(), None).await?;
    Ok(pull)
}

/// Gives new words to the open pull request of a branch. Without a change, nothing leaves.
pub async fn edit(engine: &Shared, slug: &str, branch: &str, words: &PullDraft) -> Result<(), Refusal> {
    let is_it = |pull: &&Pull| {
        pull.state == PullState::Open && pull.head.branch == branch && pull.slug.eq_ignore_ascii_case(slug)
    };
    let pull = engine.state().pulls.values().find(is_it).cloned();
    let pull = pull.ok_or_else(|| not_found("the pull request of this branch is not open any more"))?;
    if (&pull.title, pull.body.trim()) == (&words.title, words.body.trim()) {
        return Ok(());
    }
    client(engine).await?.edit(&PullAt::from(&pull), &words.title, &words.body).await.map_err(refused)?;
    refresh(engine, &pull.id).await
}

/// The checks of a commit. The open pull request of the commit keeps them, so the thread shows each one as it ends.
pub async fn checks(engine: &Shared, slug: &str, sha: &str) -> Result<review::Checks, Refusal> {
    let read = client(engine).await?.checks(slug, sha).await;
    let of_commit =
        |pull: &&Pull| pull.state == PullState::Open && pull.head.sha == sha && pull.slug.eq_ignore_ascii_case(slug);
    let known = engine.state().pulls.values().find(of_commit).cloned();
    if let Some(known) = known {
        let mut pull = known.clone();
        watch::know_checks(&mut pull, Some(&known), read.clone(), Timestamp::now());
        if pull != known {
            engine.brain.told(Fact::PullSeen { pull, notice: None, workspace: None }).await?;
        }
    }
    read.map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    #[test]
    fn only_the_pulls_of_this_forge_are_known() {
        let here = Pull { url: "https://forge.test/team/app/pulls/1".into(), ..fixtures::pull("a") };
        let elsewhere = Pull { url: "https://other.test/team/app/pulls/1".into(), ..fixtures::pull("b") };
        let pulls = [(here.id.clone(), here), (elsewhere.id.clone(), elsewhere)];
        let known = on_forge(pulls.iter().map(|(id, pull)| (id, pull)), "https://forge.test");
        assert_eq!(known.iter().map(|pull| pull.id.as_str()).collect::<Vec<_>>(), ["a"]);
    }
}
