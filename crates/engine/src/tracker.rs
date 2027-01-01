//! The tickets: the watch of the tracker, the page of a ticket and what the user writes on it.

use crate::{Shared, blocking, failed, not_found};
use core_logic::Fact;
use protocol::*;
use review::token::{Token, TokenStore};
use std::{
    collections::{BTreeSet, HashSet},
    path::Path,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{sync::Notify, time::Instant};
use tracker::{
    Address, Followed, FullTicket, Tracker, TrackerError, adf,
    watch::{self, Search},
};

const MIN_POLL: Duration = Duration::from_secs(30);
const MAX_PAUSE: Duration = Duration::from_secs(10 * 60);
/// Each ticket that the user keeps and that the search does not give costs one request at each poll.
const MAX_ALONE: usize = 30;
/// The projects whose statuses show in the settings. Each one costs one request.
const MAX_PROJECTS: usize = 12;
/// How long a board can take. The tickets and the other teams wait for it.
const BOARD: Duration = Duration::from_secs(15);
/// After this number of boards in a row without an answer, the others are not asked.
const SILENT: usize = 2;
/// How much the clock of the tracker can be late on this one, in milliseconds.
const CLOCK: i64 = 2 * 60 * 1000;

pub struct Desk {
    tokens: TokenStore,
    /// A change of the settings or of the token replaces it.
    client: tokio::sync::Mutex<Option<(Address, Arc<dyn Tracker>)>>,
    wake: Notify,
    /// Moves at the start and at the end of each write. A read that a write crossed can be older than the write.
    writes: AtomicU64,
    /// The tickets that a link opened. They stay until the engine stops.
    linked: Mutex<HashSet<TicketId>>,
    last: Mutex<LastRead>,
}

/// The last read of the search. A ticket that arrives after it is new, except if the question changed.
enum LastRead {
    /// Before the start of this engine. The store has its tickets.
    Stored,
    Never,
    /// A new address and a new token each make a new client.
    Of(Arc<dyn Tracker>, Search),
}

impl Desk {
    pub fn new(folder: &Path, token_file: bool) -> Self {
        let folder = folder.join("tracker");
        let tokens = match token_file {
            true => TokenStore::file_only(folder),
            false => TokenStore::new(format!("{}-tracker", link::FOLDER), folder),
        };
        Self {
            tokens,
            client: Default::default(),
            wake: Notify::new(),
            writes: AtomicU64::new(0),
            linked: Mutex::default(),
            last: Mutex::new(LastRead::Stored),
        }
    }

    /// Starts the next poll now.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    fn writing(&self) -> Writing<'_> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        Writing(&self.writes)
    }

    fn writes(&self) -> u64 {
        self.writes.load(Ordering::SeqCst)
    }

    fn is_linked(&self, ticket: &TicketId) -> bool {
        self.linked.lock().unwrap_or_else(PoisonError::into_inner).contains(ticket)
    }

    fn set_last(&self, last: LastRead) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = last;
    }

    /// The app asked the same question before. `stored`: the store has tickets that only a read of the search leaves.
    fn follows(&self, tracker: &Arc<dyn Tracker>, search: &Search, stored: bool) -> bool {
        match &*self.last.lock().unwrap_or_else(PoisonError::into_inner) {
            LastRead::Stored => stored,
            LastRead::Never => false,
            LastRead::Of(before, asked) => Arc::ptr_eq(before, tracker) && asked == search,
        }
    }
}

struct Writing<'a>(&'a AtomicU64);

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn refused(error: TrackerError) -> Refusal {
    Refusal::new(error.code(), error.to_string())
}

fn not_configured(detail: &str) -> Refusal {
    Refusal::new(RefusalCode::NotConfigured, detail)
}

fn address(engine: &Shared) -> Result<Address, Refusal> {
    let settings = &engine.state().settings.tracker;
    let url = settings.url.clone().filter(|url| !url.trim().is_empty());
    let url = url.ok_or_else(|| not_configured("write the address of the tracker in the settings"))?;
    if settings.email.trim().is_empty() {
        return Err(not_configured("write the email of your account in the settings"));
    }
    Ok(Address { url, email: settings.email.clone(), owner_field: settings.owner_field.clone() })
}

/// The client of the tracker of the settings.
async fn client(engine: &Shared) -> Result<Arc<dyn Tracker>, Refusal> {
    let address = address(engine)?;
    let mut client = engine.tracker.client.lock().await;
    if let Some((known, client)) = &*client
        && *known == address
    {
        return Ok(client.clone());
    }
    let (engine, account) = (engine.clone(), address.url.clone());
    let token = blocking(move || engine.tracker.tokens.read(&account)).await.map_err(failed)?;
    let (token, _) = token.ok_or_else(|| not_configured("Add the token of the tracker in the settings"))?;
    let new = tracker::connect(&address, &tracker::Token::new(token.expose())).map_err(refused)?;
    *client = Some((address, new.clone()));
    Ok(new)
}

/// Keeps the token and makes sure that the tracker accepts it. An empty token deletes the known one.
pub async fn store_token(engine: &Shared, token: &str) -> Result<(), Refusal> {
    let token = Token::new(token);
    let present = !token.is_empty();
    let url = engine.state().settings.tracker.url.clone();
    if present {
        let tracker = tracker::connect(&address(engine)?, &tracker::Token::new(token.expose())).map_err(refused)?;
        match tracker.me().await {
            // The computer can be offline. The next poll says it if the token is wrong.
            Ok(_) | Err(TrackerError::Offline(_)) => {}
            Err(error) => return Err(refused(error)),
        }
    }
    if let Some(url) = url {
        let shared = engine.clone();
        let stored = blocking(move || match present {
            true => shared.tracker.tokens.write(&url, &token).map(drop),
            false => shared.tracker.tokens.delete(&url),
        });
        stored.await.map_err(failed)?;
    }
    *engine.tracker.client.lock().await = None;
    engine.tracker.set_last(LastRead::Never);
    engine.known.set_tracker_read(None);
    tell_teams(engine, Vec::new());
    engine.brain.told(Fact::TrackerTokenStored { present }).await
}

/// Reads the tickets until the engine stops.
pub async fn watch(engine: Shared) {
    let mut failures = 0u32;
    let (mut told, mut told_cut) = (None, false);
    loop {
        let (poll, connected) = {
            let settings = &engine.state().settings.tracker;
            (Duration::from_secs(settings.poll_secs.into()).max(MIN_POLL), settings.is_connected())
        };
        if connected {
            let read = poll_once(&engine).await;
            let refusal = read.as_ref().err().cloned();
            let Poll { tickets, is_cut } = read.unwrap_or_default();
            let last = TrackerRead { at: Timestamp::now(), tickets, refusal: refusal.clone() };
            engine.known.set_tracker_read(Some(last.clone()));
            engine.live(Live::TrackerRead(last));
            if is_cut && !told_cut {
                let detail = format!(
                    "The projects have more than {tickets} tickets. The app has the newest ones, yours and the ones of \
                     your teams. Write a filter in the settings."
                );
                engine.trouble(None, Refusal::new(RefusalCode::TooLarge, detail));
            }
            told_cut = is_cut || refusal.is_some() && told_cut;
            match refusal {
                None => (failures, told) = (0, None),
                Some(refusal) => {
                    failures += 1;
                    tracing::info!(%refusal, failures, "the tracker did not answer");
                    // A computer without a network is usual. The other errors need the user, one time.
                    if refusal.code != RefusalCode::Offline && told != Some(refusal.code) {
                        told = Some(refusal.code);
                        let part = refusal.code.name();
                        tracing::warn!(code = "tracker.poll", part, error = %refusal, "The tracker did not answer");
                        engine.trouble(None, refusal);
                    }
                }
            }
        }
        let pause = (poll * 2u32.saturating_pow(failures.min(6))).min(MAX_PAUSE.max(poll));
        tokio::select! {
            () = tokio::time::sleep(pause) => {}
            () = engine.tracker.wake.notified() => failures = 0,
        }
    }
}

#[derive(Default)]
struct Poll {
    tickets: u32,
    is_cut: bool,
}

#[tracing::instrument(name = "tracker.poll", skip_all)]
async fn poll_once(engine: &Shared) -> Result<Poll, Refusal> {
    let tracker = client(engine).await?;
    let mut teams = read_teams(engine, &*tracker).await;
    let poll = read_tickets(engine, tracker, &teams).await;
    if poll.is_err() {
        teams = without_tickets(teams, &engine.known.teams());
    }
    // A window that knows a sprint before its tickets would say that the sprint is empty.
    tell_teams(engine, teams);
    poll
}

/// The sprints of each followed team. A team that did not answer this time keeps the ones that the app knows.
async fn read_teams(engine: &Shared, tracker: &dyn Tracker) -> Vec<TeamRead> {
    let teams = engine.state().settings.tracker.teams.clone();
    let teams: Vec<u64> = teams.iter().map(|team| team.id).take(TrackerSettings::TEAMS).collect();
    let mut known = engine.known.teams();
    known.retain(|read| teams.contains(&read.team));
    let silence = || Err(TrackerError::Offline("no answer in time".into()));
    let mut silent = 0;
    let mut reads = Vec::new();
    for team in teams {
        let old = known.iter().find(|read| read.team == team).cloned();
        let of = |sprints: Option<Vec<Sprint>>| TeamRead {
            team,
            has_sprints: sprints.is_some(),
            sprints: sprints.unwrap_or_default(),
            refusal: None,
        };
        let read = match silent < SILENT {
            true => tokio::time::timeout(BOARD, tracker.sprints(team)).await.unwrap_or_else(|_| silence()),
            false => silence(),
        };
        silent = if matches!(read, Err(TrackerError::Offline(_))) { silent + 1 } else { 0 };
        match read {
            Ok(sprints) => reads.push(of(sprints)),
            Err(error) => {
                tracing::info!(%error, "the sprints of a team were not read");
                let refusal = refused(error);
                let is_passing = matches!(refusal.code, RefusalCode::Failed | RefusalCode::Offline);
                let new = TeamRead { refusal: Some(refusal), ..of(Some(Vec::new())) };
                reads.push(old.filter(|old| is_passing && old.refusal.is_none()).unwrap_or(new));
            }
        }
    }
    reads
}

/// A sprint whose tickets did not come would look empty. A team keeps what the app knows of it, or it stays unread.
fn without_tickets(teams: Vec<TeamRead>, known: &[TeamRead]) -> Vec<TeamRead> {
    let of = |read: TeamRead| match read.refusal {
        Some(_) => Some(read),
        None => known.iter().find(|known| known.team == read.team).cloned(),
    };
    teams.into_iter().filter_map(of).collect()
}

fn tell_teams(engine: &Shared, teams: Vec<TeamRead>) {
    if engine.known.set_teams(teams.clone()) {
        engine.live(Live::Teams(teams));
    }
}

async fn read_tickets(engine: &Shared, tracker: Arc<dyn Tracker>, teams: &[TeamRead]) -> Result<Poll, Refusal> {
    let (search, known, stored) = {
        let state = engine.state();
        let settings = &state.settings.tracker;
        let search = Search::new(&settings.projects, Some(&settings.query));
        let stored = state.tickets.values().any(|ticket| is_on(&*tracker, ticket) && !state.keeps_ticket(ticket));
        (search, state.tickets.values().cloned().collect::<Vec<Ticket>>(), stored)
    };
    // A new sprint brings no ticket of the user: the search gives all of them without it.
    let follows = engine.tracker.follows(&tracker, &search, stored);
    let writes = engine.tracker.writes();
    let sprints = teams.iter().flat_map(|team| &team.sprints).filter_map(|sprint| sprint.id);
    let asked = search.clone().sprints(sprints);
    let Followed { tickets: mut read, is_cut } = tracker.search(&asked).await.map_err(refused)?;
    let poll = Poll { tickets: u32::try_from(read.len()).unwrap_or(u32::MAX), is_cut };
    read.extend(kept_alone(engine, &*tracker, &known, &read).await);
    if engine.tracker.writes() != writes {
        engine.tracker.wake();
        return Ok(poll);
    }
    let watch::Changes { changed, mut gone } = watch::changed(&known, read);
    gone.retain(|ticket| !engine.tracker.is_linked(ticket));
    if !changed.is_empty() || !gone.is_empty() {
        engine.brain.told(Fact::TicketsRead { changed, gone, follows }).await?;
    }
    engine.tracker.set_last(LastRead::Of(tracker, search));
    Ok(poll)
}

/// The tickets that the user keeps and that are not in `read`. The app reads them one by one.
async fn kept_alone(engine: &Shared, tracker: &dyn Tracker, known: &[Ticket], read: &[Ticket]) -> Vec<Ticket> {
    let there: HashSet<&TicketId> = read.iter().map(|ticket| &ticket.id).collect();
    let keys: Vec<String> = {
        let state = engine.state();
        let kept = |ticket: &&Ticket| state.keeps_ticket(ticket) || engine.tracker.is_linked(&ticket.id);
        let alone = known.iter().filter(|ticket| !there.contains(&ticket.id) && is_on(tracker, ticket));
        alone.filter(kept).take(MAX_ALONE).map(|ticket| ticket.key.clone()).collect()
    };
    let mut tickets = Vec::new();
    for key in keys {
        match tracker.ticket(&key).await {
            Ok(ticket) => tickets.push(ticket),
            Err(TrackerError::Offline(_)) => break,
            Err(error) => tracing::info!(%error, "a ticket that the user keeps was not read"),
        }
    }
    tickets
}

fn is_on(tracker: &dyn Tracker, ticket: &Ticket) -> bool {
    tracker::ticket_id(tracker.base(), &ticket.key) == ticket.id
}

/// Adds the ticket of a link that the user pasted, or of a key.
pub async fn find(engine: &Shared, text: &str) -> Result<TicketId, Refusal> {
    let invalid = |detail: String| Refusal::new(RefusalCode::Invalid, detail);
    let at = tracker::parse_link(text).ok_or_else(|| invalid("paste the link of a ticket, or its key".into()))?;
    let tracker = client(engine).await?;
    if !at.is_on(tracker.base()) {
        return Err(invalid(format!("{} is not the tracker of the settings", at.base.unwrap_or_default())));
    }
    let ticket = tracker.ticket(&at.key).await.map_err(refused)?;
    let id = ticket.id.clone();
    engine.tracker.linked.lock().unwrap_or_else(PoisonError::into_inner).insert(id.clone());
    seen(engine, ticket).await?;
    Ok(id)
}

/// An answer that is older than the known ticket changes nothing.
async fn seen(engine: &Shared, read: Ticket) -> Result<(), Refusal> {
    let known: Vec<Ticket> = engine.state().tickets.get(&read.id).cloned().into_iter().collect();
    let changed = watch::changed(&known, vec![read]).changed;
    if changed.is_empty() {
        return Ok(());
    }
    engine.brain.told(Fact::TicketsRead { changed, gone: Vec::new(), follows: false }).await
}

/// The client and the key of a known ticket.
async fn on(engine: &Shared, id: &TicketId) -> Result<(Arc<dyn Tracker>, String), Refusal> {
    let ticket = engine.state().tickets.get(id).cloned().ok_or_else(|| not_found("this ticket is not known"))?;
    let tracker = client(engine).await?;
    if !is_on(&*tracker, &ticket) {
        let detail = format!("{} is not on the tracker of the settings", ticket.key);
        return Err(Refusal::new(RefusalCode::Invalid, detail));
    }
    Ok((tracker, ticket.key))
}

pub async fn page(engine: &Shared, id: &TicketId) -> Result<TicketPage, Refusal> {
    let (tracker, key) = on(engine, id).await?;
    let writes = engine.tracker.writes();
    let (page, ticket) = tokio::try_join!(tracker.page(&key), tracker.ticket(&key)).map_err(refused)?;
    if engine.tracker.writes() == writes {
        seen(engine, ticket).await?;
    }
    Ok(page)
}

/// All that the tracker says about a ticket before `by`. The state does not keep a ticket that it does not know.
#[tracing::instrument(name = "tracker.full", skip_all)]
pub async fn full(engine: &Shared, key: &str, by: Instant) -> Result<FullTicket, Refusal> {
    let tracker = client(engine).await?;
    let writes = engine.tracker.writes();
    let full = tracker.full(key, by).await.map_err(refused)?;
    let is_known = engine.state().tickets.contains_key(&full.ticket.id);
    if is_known && engine.tracker.writes() == writes {
        seen(engine, full.ticket.clone()).await?;
    }
    Ok(full)
}

/// The answer of the tracker, or a refusal at the time `by`.
async fn until<T>(by: Instant, read: impl Future<Output = Result<T, TrackerError>>) -> Result<T, Refusal> {
    let late = |_| Err(TrackerError::Offline("no answer in time".into()));
    tokio::time::timeout_at(by, read).await.unwrap_or_else(late).map_err(refused)
}

/// The last change of a ticket. The state does not keep the ticket.
pub async fn changed_at(engine: &Shared, key: &str) -> Result<Timestamp, Refusal> {
    client(engine).await?.ticket(key).await.map(|ticket| ticket.updated_at).map_err(refused)
}

/// Who changed which field of a ticket, from the oldest.
pub async fn history(engine: &Shared, key: &str, by: Instant) -> Result<Vec<TicketEvent>, Refusal> {
    let tracker = client(engine).await?;
    until(by, tracker.history(key)).await
}

/// Puts a file of a ticket at `place`. A file that is there with the same size stays.
pub async fn file(engine: &Shared, file: &TicketFile, place: &Path, by: Instant) -> Result<(), Refusal> {
    let (here, bytes) = (place.to_path_buf(), file.bytes);
    let is_there = move || std::fs::metadata(here).is_ok_and(|meta| meta.is_file() && meta.len() == bytes);
    if blocking(is_there).await {
        return Ok(());
    }
    let tracker = client(engine).await?;
    let content = until(by, tracker.file(&file.url)).await?;
    let place = place.to_path_buf();
    blocking(move || crate::files::replace(&place, &content)).await.map_err(failed)
}

pub async fn people(engine: &Shared, id: &TicketId, text: &str) -> Result<Vec<Person>, Refusal> {
    let (tracker, key) = on(engine, id).await?;
    tracker.people(&key, text).await.map_err(refused)
}

/// The statuses of the projects that the user follows and of the known tickets, with each name one time.
pub async fn statuses(engine: &Shared) -> Result<Vec<TicketStatus>, Refusal> {
    let tracker = client(engine).await?;
    let projects: BTreeSet<String> = {
        let state = engine.state();
        let used = state.tickets.values().filter_map(|ticket| ticket.key.rsplit_once('-')).map(|(project, _)| project);
        used.chain(state.settings.tracker.projects.iter().map(String::as_str)).map(str::to_uppercase).collect()
    };
    let (mut all, mut failure) = (Vec::<TicketStatus>::new(), None);
    for project in projects.into_iter().take(MAX_PROJECTS) {
        match tracker.statuses(&project).await {
            Ok(statuses) => {
                let new = statuses.into_iter().filter(|one| !all.iter().any(|known| known.name == one.name));
                let new: Vec<_> = new.collect();
                all.extend(new);
            }
            Err(error) => failure = Some(error),
        }
    }
    match failure {
        Some(error) if all.is_empty() => Err(refused(error)),
        _ => {
            all.sort_by_key(|status| status.stage);
            Ok(all)
        }
    }
}

/// The boards of the tracker whose name has the text.
pub async fn boards(engine: &Shared, text: &str) -> Result<Vec<TrackerBoard>, Refusal> {
    client(engine).await?.boards(text).await.map_err(refused)
}

/// The settings name a status without its id, and two projects can use one name.
fn is_same(status: &TicketStatus, other: &TicketStatus) -> bool {
    status.id == other.id || status.name.eq_ignore_ascii_case(&other.name)
}

fn has(ticket: &Ticket, edit: &TicketEdit) -> bool {
    match edit {
        TicketEdit::Move { to, .. } => is_same(&ticket.status, &to.to),
        TicketEdit::Owner(owner) => ticket.owner == *owner,
        TicketEdit::Assignee(assignee) => ticket.assignee == *assignee,
    }
}

/// Writes the edit, then reads the ticket again, because the tracker can change other fields with it.
pub async fn edit(engine: &Shared, id: TicketId, edit: TicketEdit, before: Box<Ticket>) -> Result<(), Refusal> {
    let _writing = engine.tracker.writing();
    let (tracker, key) = match on(engine, &id).await {
        Ok(on) => on,
        Err(refusal) => return edit_failed(engine, id, edit, before, refusal).await,
    };
    let written = match with_way(&*tracker, &key, &edit).await {
        Ok(found) => tracker.edit(&key, &found).await,
        Err(refusal) => return edit_failed(engine, id, edit, before, refusal).await,
    };
    if let Err(error) = &written
        && !matches!(error, TrackerError::Unsure(_))
    {
        return edit_failed(engine, id, edit, before, refused(error.clone())).await;
    }
    match (tracker.ticket(&key).await, written) {
        (Ok(ticket), written) => {
            let done = has(&ticket, &edit);
            if let (false, Err(error)) = (done, written) {
                edit_failed(engine, id, edit, before, refused(error)).await?;
            }
            seen(engine, ticket).await
        }
        (Err(_), Err(error)) => edit_failed(engine, id, edit, before, refused(error)).await,
        (Err(error), Ok(())) => {
            tracing::info!(%error, "a ticket was not read after its edit");
            Ok(())
        }
    }
}

/// A move without an id names only the status, such as the one of an undo. The tracker says how to go there now.
async fn with_way(tracker: &dyn Tracker, key: &str, edit: &TicketEdit) -> Result<TicketEdit, Refusal> {
    let TicketEdit::Move { to, resolution } = edit else { return Ok(edit.clone()) };
    if !to.id.is_empty() {
        return Ok(edit.clone());
    }
    let page = tracker.page(key).await.map_err(refused)?;
    let asks = |way: &TicketMove| !way.resolutions.is_empty() && resolution.is_none();
    match page.moves.into_iter().find(|way| is_same(&way.to, &to.to) && !asks(way)) {
        Some(to) => Ok(TicketEdit::Move { to, resolution: resolution.clone() }),
        None => {
            let detail = format!("The tracker has no way to “{}” from here. Change the status there.", to.to.name);
            Err(Refusal::new(RefusalCode::WrongState, detail))
        }
    }
}

async fn edit_failed(
    engine: &Shared,
    ticket: TicketId,
    edit: TicketEdit,
    before: Box<Ticket>,
    refusal: Refusal,
) -> Result<(), Refusal> {
    let part = refusal.code.name();
    tracing::warn!(code = "tracker.edit", part, error = %refusal, "The tracker did not take an edit");
    let detail = format!("{} did not change. {}", before.key, refusal.detail);
    engine.brain.told(Fact::EditFailed { ticket, edit, before }).await?;
    engine.trouble(None, Refusal::new(refusal.code, detail));
    Ok(())
}

/// Sends a comment one time. If the tracker does not confirm it, the page of the ticket says whether it arrived.
pub async fn comment(engine: &Shared, id: TicketId, text: &str) -> Result<(), Refusal> {
    let _writing = engine.tracker.writing();
    let (tracker, key) = match on(engine, &id).await {
        Ok(on) => on,
        Err(refusal) => return comment_failed(engine, id, refusal).await,
    };
    let since = Timestamp(Timestamp::now().0 - CLOCK);
    match tracker.comment(&key, text).await {
        Ok(_) => {}
        Err(TrackerError::Unsure(_) | TrackerError::Broken(_)) if arrived(&*tracker, &key, text, since).await => {}
        Err(error) => return comment_failed(engine, id, refused(error)).await,
    }
    engine.brain.told(Fact::CommentLeft { ticket: id, failure: None }).await?;
    match tracker.ticket(&key).await {
        Ok(ticket) => seen(engine, ticket).await,
        Err(error) => {
            tracing::info!(%error, "a ticket was not read after its comment");
            Ok(())
        }
    }
}

/// The user can write the same words two times, so a comment of before `since` says nothing.
async fn arrived(tracker: &dyn Tracker, key: &str, text: &str, since: Timestamp) -> bool {
    let sent = adf::to_markdown(&adf::to_document(text));
    let Ok(page) = tracker.page(key).await else { return false };
    let mut mine = page.comments.iter().filter(|comment| comment.mine && comment.at >= since);
    mine.any(|comment| comment.body.trim() == sent.trim())
}

async fn comment_failed(engine: &Shared, ticket: TicketId, refusal: Refusal) -> Result<(), Refusal> {
    let part = refusal.code.name();
    tracing::warn!(code = "tracker.comment", part, error = %refusal, "A comment did not leave");
    let key = engine.state().tickets.get(&ticket).map(|ticket| ticket.key.clone()).unwrap_or_default();
    let detail = format!("The comment on {key} did not leave. {}", refusal.detail);
    engine.brain.told(Fact::CommentLeft { ticket, failure: Some(refusal.detail) }).await?;
    engine.trouble(None, Refusal::new(refusal.code, detail));
    Ok(())
}
