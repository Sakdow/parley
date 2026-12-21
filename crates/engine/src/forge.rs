//! Pull requests: the watch of the forge, their commits in the local clones, their map and the send of a review.

use crate::{Engine, Shared, blocking, failed, files::replace, not_found, notify};
use core_logic::{Fact, PullNotice};
use graph::{Folder, MapInput, Other};
use protocol::*;
use review::{
    Forge, ForgeError, PullAt, anchor,
    send::{self, Attempt, Payload, SendError},
    token::{Token, TokenStore},
    watch::{self, NoticeKind, PollOptions},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::sync::Notify;

/// The keyring can keep the token under the name of the folders that `link::take_folders` moves.
const OTHER_SERVICE: &str = "ide-forge";
const MIN_POLL: Duration = Duration::from_secs(15);
const MAX_PAUSE: Duration = Duration::from_secs(10 * 60);
/// The date of a pull request does not move when a remark is resolved, so some polls read everything.
const FULL_POLL: u32 = 10;
const KEPT_DIFFS: usize = 12;
const KEPT_MAPS: usize = 8;
/// The map does not read a larger file. It is data or generated code.
const MAP_FILE_BYTES: u64 = 2 * 1024 * 1024;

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

#[derive(Default)]
struct Inner {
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
            match poll_once(&engine, round.is_multiple_of(FULL_POLL)).await {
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
    let name = format!("{}-pr-{}", repo.name, pull.number);
    let path = engine.options.folder.join("worktrees").join(repo.id.as_str()).join(name);
    let (git, head) = (engine.git.clone(), pull.head.sha.clone());
    let made = blocking(move || git.repo(&repo.path).detached_worktree(&path, &head).map(|tree| tree.path));
    made.await.map_err(failed)
}

/// A throwaway copy of a pull request where Claude changes and runs the code during a pass. Each pass gets a new one.
pub async fn copy(engine: &Shared, id: &PullId) -> Result<PathBuf, Refusal> {
    let (pull, repo) = have_commits(engine, id).await?;
    let path = copy_path(engine, &pull, &repo);
    let (git, head) = (engine.git.clone(), pull.head.sha.clone());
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
    let (pull, repo) = have_commits(engine, id).await?;
    let now = Seen::of(&pull);
    let old: Option<Seen> = engine.forge.load(id, "seen");
    if let Some(old) = old.filter(|old| *old != now) {
        let waiting: Vec<ReviewMessage> =
            engine.state().messages.values().filter(|m| m.pull == *id && m.state.is_editable()).cloned().collect();
        if !waiting.is_empty() {
            let (git, now) = (engine.git.clone(), now.clone());
            let moves = blocking(move || {
                let repo = git.repo(&repo.path);
                let before = repo.range_diff(&old.base, &old.head)?;
                let after = repo.range_diff(&now.base, &now.head)?;
                Ok::<_, git::Error>(moves(&waiting, &before, &after))
            });
            match moves.await {
                Ok(moves) if moves.is_empty() => {}
                Ok(moves) => engine.brain.told(Fact::AnchorsMoved { moves }).await?,
                // A forced push can delete the old commit. The messages keep their line.
                Err(error) => tracing::info!(%error, "the messages did not follow the new commits"),
            }
        }
    }
    engine.forge.store(id, "seen", &now)
}

fn moves(messages: &[ReviewMessage], before: &[FileDiff], after: &[FileDiff]) -> Vec<(MessageId, Option<Anchor>)> {
    messages
        .iter()
        .filter_map(|message| match anchor::follow(&message.anchor, before, after) {
            anchor::Follow::Same if message.state == MessageState::Lost => {
                Some((message.id.clone(), Some(message.anchor.clone())))
            }
            anchor::Follow::Same => None,
            anchor::Follow::Moved(anchor) => Some((message.id.clone(), Some(anchor))),
            anchor::Follow::Lost => Some((message.id.clone(), None)),
        })
        .collect()
}

fn kept<T: Clone>(list: &mut VecDeque<(String, T)>, key: &str) -> Option<T> {
    list.iter().find(|(known, _)| known == key).map(|(_, value)| value.clone())
}

fn keep<T>(list: &mut VecDeque<(String, T)>, key: String, value: T, max: usize) {
    list.push_front((key, value));
    list.truncate(max);
}

/// The difference of a pull request, from the local clone. Without a clone, it comes from the forge.
pub async fn diff(engine: &Shared, id: &PullId) -> Result<Diff, Refusal> {
    let pull = engine.pull(id)?;
    let key = format!("{id} {} {}", pull.base.sha, pull.head.sha);
    if let Some(diff) = kept(&mut engine.forge.inner().diffs, &key) {
        return Ok(diff);
    }
    let diff = match have_commits(engine, id).await {
        Ok((pull, repo)) => {
            let git = engine.git.clone();
            blocking(move || git.repo(&repo.path).range_diff(&pull.base.sha, &pull.head.sha)).await.map_err(failed)?
        }
        Err(refusal) => {
            tracing::debug!(%refusal, "the difference comes from the forge");
            client(engine).await?.diff(&PullAt::from(&pull)).await.map_err(refused)?
        }
    };
    let diff = Arc::new(diff);
    keep(&mut engine.forge.inner().diffs, key, diff.clone(), KEPT_DIFFS);
    Ok(diff)
}

/// The files of one commit, for the map.
struct Commit(git::Objects);

impl graph::Source for Commit {
    fn files(&self) -> Vec<String> {
        self.0.files().unwrap_or_default()
    }

    fn read(&self, path: &str) -> Option<Arc<str>> {
        let bytes = self.0.read(path, MAP_FILE_BYTES).ok()??;
        String::from_utf8(bytes).ok().map(Arc::from)
    }
}

/// The modules before and after the pull request, and what the user must judge first.
#[tracing::instrument(name = "forge.map", skip_all)]
pub async fn map(engine: &Shared, id: &PullId) -> Result<ArchMap, Refusal> {
    let (pull, repo) = have_commits(engine, id).await?;
    let skips = engine.state().settings.review.map_skips.clone();
    let choices = [pull.review.ignored_names.join(","), skips.join(",")].join(" ");
    let key = format!("{id} {} {} {choices}", pull.base.sha, pull.head.sha);
    let known = kept(&mut engine.forge.inner().maps, &key);
    let map = match known {
        Some(map) => map,
        None => {
            let mut files = Vec::clone(&*diff(engine, id).await?);
            files.retain(|file| !is_skipped(&file.path, &skips));
            let others = neighbours(engine, &repo.id);
            let (git, cache) = (engine.git.clone(), engine.forge.cache.clone());
            let ignored_names = pull.review.ignored_names.clone();
            let made = blocking(move || {
                let repo = git.repo(&repo.path);
                let before = Commit(repo.objects(&pull.base.sha)?);
                let after = Commit(repo.objects(&pull.head.sha)?);
                let folders: Vec<(String, Folder)> =
                    others.into_iter().filter_map(|(name, path)| Some((name, Folder::open(&path).ok()?))).collect();
                let others: Vec<Other<'_>> = folders.iter().map(|(name, source)| Other { name, source }).collect();
                let options = graph::Options { cache, ignored_names, ..graph::Options::default() };
                let input = MapInput { before: &before, after: &after, files: &files, others: &others };
                Ok::<_, git::Error>(graph::map(input, &options))
            });
            let map = Arc::new(made.await.map_err(failed)?);
            keep(&mut engine.forge.inner().maps, key, map.clone(), KEPT_MAPS);
            map
        }
    };
    let mut map = ArchMap::clone(&map);
    let state = engine.state();
    for point in &mut map.points {
        let Some(anchor) = &point.anchor else { continue };
        let about = |message: &&ReviewMessage| {
            message.pull == *id && message.anchor.path == anchor.path && message.anchor.line == anchor.line
        };
        point.message = state.messages.values().find(about).map(|message| message.id.clone());
    }
    Ok(map)
}

/// `skips` has names of folders and ends of file names.
fn is_skipped(path: &str, skips: &[String]) -> bool {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    skips.iter().filter(|skip| !skip.is_empty()).any(|skip| {
        let skip = skip.trim_matches('/');
        name.ends_with(skip) || folders.split('/').any(|folder| folder == skip)
    })
}

/// The other repositories of the same workspaces. One of them can read a name that the pull request removes.
fn neighbours(engine: &Engine, repo: &RepoId) -> Vec<(String, PathBuf)> {
    let state = engine.state();
    let mut ids: Vec<&RepoId> = state
        .workspaces
        .values()
        .filter(|workspace| workspace.repos.contains(repo))
        .flat_map(|workspace| &workspace.repos)
        .filter(|id| *id != repo)
        .collect();
    ids.sort();
    ids.dedup();
    ids.into_iter().filter_map(|id| state.repos.get(id)).map(|repo| (repo.name.clone(), repo.path.clone())).collect()
}

/// Sends the messages one time only, also after a crash in the middle.
#[tracing::instrument(name = "forge.send", skip_all, fields(messages = messages.len(), whole, again))]
pub async fn send(
    engine: &Shared,
    id: &PullId,
    messages: &[MessageId],
    whole: bool,
    again: bool,
) -> Result<(), Refusal> {
    let (pull, chosen, settings) = {
        let state = engine.state();
        let pull = state.pulls.get(id).cloned().ok_or_else(|| not_found("this pull request is not known"))?;
        let chosen: Vec<ReviewMessage> = messages.iter().filter_map(|id| state.messages.get(id)).cloned().collect();
        (pull, chosen, state.settings.review.clone())
    };
    let (verdict, general) =
        if whole { (pull.review.verdict, pull.review.general.as_str()) } else { (Verdict::Comment, "") };
    let payload = send::plan(&pull, &chosen, verdict, general, &settings)
        .map_err(|error| Refusal::new(RefusalCode::Invalid, error.to_string()))?;
    let last: Option<Payload> = engine.forge.load(id, "send");
    let attempt = if again || last.is_some() { Attempt::Again } else { Attempt::First };
    let forge = client(engine).await?;
    engine.forge.store(id, "send", &payload)?;
    match send::submit(&*forge, &payload, attempt).await {
        Ok(receipt) => {
            engine.forge.forget(id, "send");
            let sent = receipt.remarks.into_iter().map(|(message, remote)| (message, remote.unwrap_or(0))).collect();
            engine.brain.told(Fact::MessagesSent { pull: id.clone(), sent, whole }).await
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
    let forge = client(engine).await?;
    let remotes = send::take_back(&*forge, &PullAt::from(&pull), remote).await.map_err(refused)?;
    if remotes.is_empty() {
        return Err(not_found("the forge does not have this message any more"));
    }
    engine.brain.told(Fact::TakenBack { pull: id.clone(), remotes }).await
}

/// What people wrote on a pull request, for a page that shows it.
pub async fn talks(engine: &Shared, id: &PullId) -> Result<Vec<Talk>, Refusal> {
    let pull = engine.pull(id)?;
    let forge = client(engine).await?;
    Ok(review::everything(&*forge, &PullAt::from(&pull), pull.mine).await.map_err(refused)?.shown())
}

pub async fn answer(engine: &Shared, id: &PullId, place: Option<&TalkPlace>, text: &str) -> Result<(), Refusal> {
    let pull = engine.pull(id)?;
    let forge = client(engine).await?;
    review::answer(&*forge, &PullAt::from(&pull), place, text, &pull.head.sha).await.map_err(refused)?;
    engine.forge.wake();
    Ok(())
}

pub async fn discussion(engine: &Shared, pull: &Pull) -> Result<review::Discussion, Refusal> {
    let forge = client(engine).await?;
    review::discussion(&*forge, &PullAt::from(pull), pull.mine).await.map_err(refused)
}

/// What the other people wrote on a pull request of the user, as a message for Claude.
pub async fn remarks(engine: &Shared, pull: &Pull) -> Result<String, Refusal> {
    let discussion = discussion(engine, pull).await?;
    engine.write(&prompts::TREAT, Some(&pull.slug), &review::prompt::treat(pull, &discussion))
}

/// Opens a pull request for a branch that is on the forge. It gives the one that exists if there is one.
pub async fn open(engine: &Shared, slug: &str, new: &review::NewPull) -> Result<Pull, Refusal> {
    let forge = client(engine).await?;
    let pull = forge.open(slug, new).await.map_err(refused)?.pull;
    seen(engine, pull.clone(), None).await?;
    Ok(pull)
}

/// The checks of a commit. The open pull request of the commit keeps them, so the thread shows each one as it ends.
pub async fn checks(engine: &Shared, slug: &str, sha: &str) -> Result<review::Checks, Refusal> {
    let checks = client(engine).await?.checks(slug, sha).await.map_err(refused)?;
    let of_commit =
        |pull: &&Pull| pull.state == PullState::Open && pull.head.sha == sha && pull.slug.eq_ignore_ascii_case(slug);
    let pull = engine.state().pulls.values().find(of_commit).cloned();
    if let Some(pull) = pull.filter(|pull| pull.checks.as_ref() != Some(&checks)) {
        let pull = Pull { checks: Some(checks.clone()), ..pull };
        engine.brain.told(Fact::PullSeen { pull, notice: None, workspace: None }).await?;
    }
    Ok(checks)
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

    #[test]
    fn a_short_list_forgets_the_oldest() {
        let mut list = VecDeque::new();
        for number in 0..4 {
            keep(&mut list, number.to_string(), number, 3);
        }
        assert_eq!((kept(&mut list, "0"), kept(&mut list, "3")), (None, Some(3)));
    }
}
