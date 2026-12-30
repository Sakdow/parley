//! One `claude` process for each thread that works. It starts with the first message and ends after some idle minutes.

mod agents;
mod alone;
mod launch;
mod pump;

pub use alone::{ask, check, keep_limits, limits};
pub use launch::THREAD_VARIABLE;

use crate::{Shared, blocking, brief, failed, forge, login, prompt};
use claude::{Answer, ContextUsage, Session, Stopped};
use context::Tracker;
use core_logic::{AgentFact, Fact};
use prompts::Values;
use protocol::*;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

const SUMMARY_WAIT: Duration = Duration::from_secs(300);
const EXIT_WAIT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Sessions(Mutex<HashMap<ThreadId, Arc<Slot>>>);

struct Slot {
    thread: ThreadId,
    tracker_file: PathBuf,
    /// One start, one send or one summary at a time.
    gate: tokio::sync::Mutex<()>,
    inner: Mutex<Inner>,
}

struct Inner {
    running: Option<Running>,
    /// The messages that Claude Code has and that no finished turn read.
    sent: Vec<Sent>,
    /// The turn that reads the last message.
    current: Option<TurnId>,
    /// The user stopped these turns before their message left.
    stopped: HashSet<TurnId>,
    /// From the call to the identifier of the permission.
    asks: HashMap<String, String>,
    tracker: Tracker,
    private: Option<Private>,
    working: bool,
    /// The text that Claude writes now. The finished text takes its place.
    draft: String,
    background: bool,
    /// The tasks of the subagents that work in the background, each with the call that started it.
    agents: Vec<(String, Option<String>)>,
    /// The folders or the servers changed. The process must start again before the next message.
    stale: bool,
    stopping: bool,
    /// Claude Code does not have the conversation any more, so the next process starts without it.
    lost: bool,
    /// Claude does not know the exchanges of the thread, and read no message that has them.
    blank: bool,
    last_used: Instant,
    /// Remote Control is on for this process, or on its way.
    remote: bool,
    /// The name of the session in claude.ai, once the link is there.
    named: Option<String>,
    /// The messages that a turn read before the app knew them, with the last message of Claude before each one. A message
    /// of the Claude app can come after its turn.
    unclaimed: HashMap<String, Option<String>>,
    /// The last count of Claude Code.
    weights: Option<ContextUsage>,
    /// The count is not older than the last turn, or it is on its way.
    weighed: bool,
}

struct Running {
    session: Arc<Session>,
    /// What the process got at its start. A thread that needs something else needs another process.
    setup: String,
    /// The app ends the process itself, so its end is not a fact.
    quiet: Arc<AtomicBool>,
}

struct Sent {
    id: String,
    turn: TurnId,
    index: u32,
    taken: bool,
    /// What Claude knows of the subject after this message. The disk has it when a turn reads the message.
    read: Option<String>,
    /// See `prompt::Message::fills`.
    fills: bool,
}

/// A question of the app in the conversation of the user. Its answer is not a step.
struct Private {
    text: String,
    done: oneshot::Sender<Result<String, String>>,
}

impl Slot {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn session(&self) -> Option<Arc<Session>> {
        self.inner().running.as_ref().map(|running| running.session.clone())
    }

    fn tell(&self, engine: &Shared, fact: AgentFact) {
        engine.brain.tell(Fact::Agent { thread: self.thread.clone(), fact });
    }

    fn end_stopped(&self, engine: &Shared) {
        self.tell(
            engine,
            AgentFact::TurnEnd { usage: Usage::default(), stopped: true, error: None, alone: false, reply: None },
        );
    }

    /// A turn reads this message now. `after`: see `MessageState::Taken`.
    async fn take(&self, engine: &Shared, id: &str, after: Option<String>) {
        let (turn, index, read) = {
            let mut inner = self.inner();
            let was_blank = inner.blank;
            let Some(sent) = inner.sent.iter_mut().find(|sent| sent.id == id && !sent.taken) else {
                if !inner.sent.iter().any(|sent| sent.id == id) {
                    inner.unclaimed.insert(id.to_owned(), after);
                }
                return;
            };
            sent.taken = true;
            sent.fills &= was_blank;
            let (turn, index, read, fills) = (sent.turn.clone(), sent.index, sent.read.clone(), sent.fills);
            inner.blank &= !fills;
            inner.current = Some(turn.clone());
            (turn, index, read)
        };
        if let Some(read) = read {
            self.knows(engine, index, read).await;
            // Until the disk has it, the next message finds it here.
            self.inner().sent.iter_mut().filter(|sent| sent.id == id).for_each(|sent| sent.read = None);
        }
        self.tell(engine, AgentFact::Took { turn, after });
    }

    /// Writes what Claude knows of the subject after a turn. An empty text means nothing.
    async fn knows(&self, engine: &Shared, turn: u32, what: String) {
        let (engine, thread) = (engine.clone(), self.thread.clone());
        blocking(move || brief::keep(&engine, &thread, turn, what)).await;
    }

    /// Claude Code drops a message. If no turn read it, nothing else ends the turn of the app.
    fn cancel(&self, engine: &Shared, id: &str) {
        let sent = {
            let mut inner = self.inner();
            let Some(at) = inner.sent.iter().position(|sent| sent.id == id) else { return };
            inner.sent.remove(at)
        };
        if sent.taken {
            return;
        }
        let runs = engine.running_turn(&self.thread).is_some_and(|turn| turn.id == sent.turn);
        let turn = sent.turn;
        self.tell(engine, if runs { AgentFact::Unread { turn } } else { AgentFact::Dropped { turn } });
    }

    fn save_tracker(&self) {
        let tracker = self.inner().tracker.clone();
        let written = serde_json::to_vec(&tracker).map_err(std::io::Error::from);
        if let Err(error) = written.and_then(|bytes| std::fs::write(&self.tracker_file, bytes)) {
            tracing::warn!(%error, "the equipment of a thread was not written");
        }
    }
}

impl Sessions {
    fn slots(&self) -> MutexGuard<'_, HashMap<ThreadId, Arc<Slot>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self, thread: &ThreadId) -> Option<Arc<Slot>> {
        self.slots().get(thread).cloned()
    }

    fn slot(&self, engine: &Shared, thread: &ThreadId) -> Arc<Slot> {
        let make = || {
            let folder = engine.options.folder.join("equipment");
            if let Err(error) = std::fs::create_dir_all(&folder) {
                tracing::warn!(%error, "no folder for the equipment of the threads");
            }
            let tracker_file = folder.join(format!("{thread}.json"));
            let tracker = std::fs::read(&tracker_file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
            Arc::new(Slot {
                thread: thread.clone(),
                tracker_file,
                gate: tokio::sync::Mutex::default(),
                inner: Mutex::new(Inner {
                    running: None,
                    sent: Vec::new(),
                    current: None,
                    stopped: HashSet::new(),
                    asks: HashMap::new(),
                    tracker: tracker.unwrap_or_default(),
                    private: None,
                    working: false,
                    draft: String::new(),
                    background: false,
                    agents: Vec::new(),
                    stale: false,
                    stopping: false,
                    lost: false,
                    blank: false,
                    last_used: Instant::now(),
                    remote: false,
                    named: None,
                    unclaimed: HashMap::new(),
                    weights: None,
                    weighed: false,
                }),
            })
        };
        self.slots().entry(thread.clone()).or_insert_with(make).clone()
    }

    /// Sends the message of a turn. If a turn runs, Claude reads the message at the next step.
    #[tracing::instrument(name = "session.prompt", skip_all, fields(%thread))]
    pub async fn prompt(&self, engine: &Shared, thread: &ThreadId, turn: &TurnId) -> Result<(), Refusal> {
        let slot = self.slot(engine, thread);
        let _gate = slot.gate.lock().await;
        // A stop can take the turn out of the thread.
        if slot.inner().stopped.remove(turn) {
            return Ok(());
        }
        let turn = match engine.turn(turn) {
            Ok(turn) if turn.state.is_open() => turn,
            Err(refusal) if refusal.code != RefusalCode::NotFound => return Err(refusal),
            _ => return Ok(()),
        };
        let mut thread = engine.thread(thread)?;
        let question = !matches!(turn.origin, Origin::Review { .. });
        let mut moment = brief::Moment { question, ..brief::Moment::default() };
        if let Some(pull) = thread.reviewed() {
            // The folder comes after, so it has the last commit.
            moment.old = moment.soon(forge::refresh(engine, pull)).await.err();
            match forge::review_folder(engine, pull).await {
                Ok(cwd) if thread.cwd.as_ref() != Some(&cwd) => {
                    engine.brain.told(Fact::WorktreeReady { thread: thread.id.clone(), repo: None, cwd }).await?;
                    // Claude Code keeps a conversation for one folder: the new folder starts a new one.
                    let mut inner = slot.inner();
                    (inner.stale, inner.lost, inner.blank) = (true, true, true);
                    drop(inner);
                    thread = engine.thread(&thread.id)?;
                }
                Ok(_) => {}
                Err(refusal) if matches!(turn.origin, Origin::Review { .. }) => return Err(refusal),
                // The old folder is gone, so the turn has no place to read the pull request. The refusal tells why.
                Err(refusal) if thread.cwd.as_ref().is_some_and(|cwd| !cwd.is_dir()) => return Err(refusal),
                Err(refusal) => {
                    tracing::info!(%refusal, "the turn reads the pull request without its worktree");
                    moment.no_folder = Some(refusal);
                }
            }
        }
        loop {
            let (message, session) = write(engine, &slot, (&thread, &turn), &mut moment).await?;
            let mut inner = slot.inner();
            // The message took time to write, and the user can stop it or take it back in that time.
            let is_open = engine.state().turns.get(&turn.id).is_some_and(|turn| turn.state.is_open());
            let is_sent = inner.sent.iter().any(|sent| sent.turn == turn.id);
            if inner.stopped.remove(&turn.id) || !is_open || is_sent {
                return Ok(());
            }
            let runs = inner.running.as_ref().is_some_and(|running| Arc::ptr_eq(&running.session, &session));
            if !runs && inner.lost {
                // The process ended before the message, and nothing else sends it to the new conversation.
                continue;
            }
            if !runs {
                // The end of the process ended the turn.
                return Ok(());
            }
            let id = match session.send(&message.text, &message.images, message.asks) {
                // The pump still has to read the end of the process. It sends the message again, or ends the turn.
                Err(claude::Error::Gone) => String::new(),
                sent => sent.map_err(failed)?,
            };
            inner.tracker.message(&turn.text);
            let (read, fills) = (message.read, message.fills);
            inner.sent.push(Sent { id, turn: turn.id, index: turn.index, taken: false, read, fills });
            inner.last_used = Instant::now();
            return Ok(());
        }
    }

    #[tracing::instrument(name = "session.interrupt", skip_all, fields(%thread))]
    pub async fn interrupt(&self, engine: &Shared, thread: &ThreadId) -> Result<(), Refusal> {
        let slot = self.slot(engine, thread);
        let (session, works, waits) = {
            let mut inner = slot.inner();
            // The message of the turn still waits behind a checkpoint or the start of the process.
            let is_sent = |turn: &Turn| inner.sent.iter().any(|sent| sent.turn == turn.id);
            let waits = engine.running_turn(thread).filter(|turn| turn.origin != Origin::Background && !is_sent(turn));
            let waits = waits.map(|turn| turn.id);
            inner.stopped.extend(waits.clone());
            let works = inner.working || !inner.sent.is_empty();
            let session = inner.running.as_ref().filter(|_| works).map(|running| running.session.clone());
            inner.stopping = session.is_some();
            (session, works, waits)
        };
        if let Some(turn) = waits {
            slot.tell(engine, AgentFact::Unread { turn });
        }
        let Some(session) = session else {
            if works {
                slot.end_stopped(engine);
            }
            return Ok(());
        };
        match session.interrupt().await {
            Ok(Stopped::Kept { cancelled }) => {
                slot.inner().stopping = false;
                for id in cancelled {
                    slot.cancel(engine, &id);
                }
                Ok(())
            }
            // The end of the process ends the turn.
            Ok(Stopped::MustResume) | Err(claude::Error::Gone) => Ok(()),
            Err(error) => Err(failed(error)),
        }
    }

    pub fn answer(
        &self,
        engine: &Shared,
        thread: &ThreadId,
        call: &str,
        allow: bool,
        rule: Option<Value>,
        message: Option<String>,
    ) -> Result<(), Refusal> {
        let late = || Refusal::new(RefusalCode::Expired, "Claude no longer waits for this answer");
        let slot = self.known(thread).ok_or_else(late)?;
        let answer = if allow {
            Answer::Allow { input: None, always: rule }
        } else {
            let scope = engine.thread(thread).ok().and_then(|thread| engine.scope(&thread));
            let values = Values::default().with("reason", message.unwrap_or_default().trim());
            Answer::deny(engine.write(&prompts::REFUSED, scope.as_deref(), &values)?)
        };
        let (permission, session) = {
            let mut inner = slot.inner();
            let permission = inner.asks.remove(call).ok_or_else(late)?;
            (permission, inner.running.as_ref().map(|running| running.session.clone()).ok_or_else(late)?)
        };
        session.answer_permission(&permission, answer).map_err(|_| late())
    }

    pub async fn set_mode(&self, thread: &ThreadId, mode: Mode) -> Result<(), Refusal> {
        match self.known(thread).and_then(|slot| slot.session()) {
            Some(session) => session.set_mode(mode).await.map_err(failed),
            None => Ok(()),
        }
    }

    pub async fn set_model(&self, thread: &ThreadId, model: Option<&str>) -> Result<(), Refusal> {
        match self.known(thread).and_then(|slot| slot.session()) {
            Some(session) => session.set_model(model).await.map_err(failed),
            None => Ok(()),
        }
    }

    /// Turns Remote Control on or off. On starts the process of the thread if it does not run. The result comes as
    /// `AgentFact::Remote`.
    pub async fn remote(&self, engine: &Shared, thread: &ThreadId, on: bool) -> Result<(), Refusal> {
        let slot = self.slot(engine, thread);
        if !on {
            let session = {
                let mut inner = slot.inner();
                (inner.remote, inner.named) = (false, None);
                inner.running.as_ref().map(|running| running.session.clone())
            };
            if let Some(session) = session
                && let Err(error) = session.remote_control(false, "").await
            {
                tracing::warn!(%error, "Remote Control did not turn off");
            }
            return Ok(());
        }
        let _gate = slot.gate.lock().await;
        let thread = engine.thread(thread)?;
        match start(engine, &slot, &thread).await {
            Ok(session) => connect(engine, &slot, session),
            Err(refusal) => slot.tell(engine, AgentFact::Remote(Remote::Failed { error: refusal.to_string() })),
        }
        Ok(())
    }

    /// Gives the title of the thread to claude.ai, once the link is there. `connect` reads the title for a link on its
    /// way.
    pub async fn name_remote(&self, engine: &Shared, thread: &ThreadId) {
        let Some(slot) = self.known(thread) else { return };
        let named = slot.inner().named.clone();
        let (Some(named), Some(session), Ok(thread)) = (named, slot.session(), engine.thread(thread)) else { return };
        if named != thread.title {
            rename(&slot, &session, thread.title).await;
        }
    }

    pub fn reconfigure(&self, thread: &ThreadId) {
        if let Some(slot) = self.known(thread) {
            slot.inner().stale = true;
        }
    }

    /// Asks Claude what another conversation must know. The question does not show in the thread.
    #[tracing::instrument(name = "session.summarize", skip_all, fields(%thread))]
    pub async fn summarize(&self, engine: &Shared, thread: &ThreadId) -> Result<String, Refusal> {
        let slot = self.slot(engine, thread);
        let _gate = slot.gate.lock().await;
        let thread = engine.thread(thread)?;
        let text = engine.write(&prompts::SUMMARIZE, engine.scope(&thread).as_deref(), &Values::default())?;
        let session = start(engine, &slot, &thread).await?;
        let (done, wait) = oneshot::channel();
        {
            let mut inner = slot.inner();
            session.send(&text, &[], false).map_err(failed)?;
            inner.private = Some(Private { text: String::new(), done });
            inner.last_used = Instant::now();
        }
        let answer = tokio::time::timeout(SUMMARY_WAIT, wait).await;
        slot.inner().private = None;
        let failure = |detail: &str| Refusal::new(RefusalCode::Failed, format!("Claude wrote no summary. {detail}"));
        match answer {
            Ok(Ok(Ok(text))) if !text.trim().is_empty() => Ok(text),
            Ok(Ok(Err(error))) => {
                login::heard(engine, Some(&error), false);
                Err(failure(&error))
            }
            Ok(_) => Err(failure("")),
            Err(_) => {
                let _ = session.interrupt().await;
                Err(failure("It did not answer in time"))
            }
        }
    }

    pub async fn close(&self, thread: &ThreadId) {
        if let Some(slot) = self.known(thread) {
            let _gate = slot.gate.lock().await;
            close(&slot).await;
        }
    }

    /// The thread does not exist any more.
    pub async fn forget(&self, engine: &Shared, thread: &ThreadId) {
        self.close(thread).await;
        if let Some(slot) = self.slots().remove(thread) {
            let _ = std::fs::remove_file(&slot.tracker_file);
        }
        let (engine, thread) = (engine.clone(), thread.clone());
        blocking(move || brief::forget(&engine, &thread)).await;
    }

    /// Ends the processes that did not work for a time. The conversation stays on the disk and continues with the next
    /// message.
    pub async fn close_idle(&self, after: Duration) {
        let slots: Vec<Arc<Slot>> = self.slots().values().cloned().collect();
        for slot in slots {
            let Ok(_gate) = slot.gate.try_lock() else { continue };
            let idle = {
                let inner = slot.inner();
                // The Claude app drives the thread through this process.
                let busy = inner.working || inner.background || !inner.sent.is_empty() || inner.remote;
                inner.running.is_some() && !busy && inner.last_used.elapsed() > after
            };
            if idle {
                close(&slot).await;
            }
        }
    }

    pub async fn close_all(&self) {
        let slots: Vec<Arc<Slot>> = self.slots().drain().map(|(_, slot)| slot).collect();
        let ends: Vec<_> = slots.into_iter().map(|slot| tokio::spawn(async move { close(&slot).await })).collect();
        for end in ends {
            let _ = end.await;
        }
    }

    pub fn count(&self) -> u32 {
        self.slots().values().filter(|slot| slot.inner().running.is_some()).count() as u32
    }

    /// Claude works, or a task in the background does.
    pub fn busy(&self) -> bool {
        self.slots().values().any(|slot| {
            let inner = slot.inner();
            inner.working || inner.background || !inner.sent.is_empty()
        })
    }

    pub fn tracker(&self, engine: &Shared, thread: &ThreadId) -> Tracker {
        self.slot(engine, thread).inner().tracker.clone()
    }

    /// What each thread of the app used, from the disk.
    pub fn trackers(&self, engine: &Shared) -> Vec<Tracker> {
        self.slots().values().for_each(|slot| slot.save_tracker());
        let files = std::fs::read_dir(engine.options.folder.join("equipment")).into_iter().flatten().flatten();
        files.filter_map(|file| serde_json::from_slice(&std::fs::read(file.path()).ok()?).ok()).collect()
    }

    /// The last count of what fills the context. If a turn came after it, Claude Code counts again and the windows
    /// receive the result. The count takes seconds, so nothing waits for it.
    pub fn weights(&self, engine: &Shared, thread: &ThreadId) -> Option<ContextUsage> {
        let slot = self.known(thread)?;
        let session = slot.session().filter(|session| session.is_running());
        let mut inner = slot.inner();
        // During a turn, Claude Code answers after the current step.
        if let Some(session) = session.filter(|_| !inner.working && !inner.weighed) {
            inner.weighed = true;
            let (slot, engine) = (slot.clone(), engine.clone());
            tokio::spawn(async move { weigh(&engine, &slot, &session).await });
        }
        inner.weights.clone()
    }

    pub async fn limits(&self) -> Option<Limits> {
        let session = {
            let slots = self.slots();
            slots.values().find_map(|slot| slot.session().filter(|session| session.is_running()))
        };
        session?.limits().await.ok()
    }

    /// Claude Code loaded a file of instructions.
    pub fn loaded(&self, engine: &Shared, thread: &ThreadId, hook: &context::InstructionsLoaded) {
        self.slot(engine, thread).inner().tracker.instructions(hook);
    }
}

async fn weigh(engine: &Shared, slot: &Slot, session: &Session) {
    match session.context().await {
        Ok(usage) if !usage.weights.is_empty() => {
            let (weights, servers) = (usage.weights.clone(), usage.servers.clone());
            slot.inner().weights = Some(usage);
            engine.live(Live::Weights { thread: slot.thread.clone(), weights, servers });
        }
        // The next question tries again.
        _ => slot.inner().weighed = false,
    }
}

async fn close(slot: &Slot) {
    let running = {
        let mut inner = slot.inner();
        inner.sent.clear();
        inner.asks.clear();
        (inner.working, inner.background, inner.stopping, inner.remote) = (false, false, false, false);
        inner.named = None;
        inner.agents.clear();
        inner.unclaimed.clear();
        inner.running.take()
    };
    if let Some(running) = running {
        running.quiet.store(true, Ordering::Relaxed);
        running.session.close().await;
        slot.save_tracker();
    }
}

/// The message of a turn, and the process that receives it.
async fn write(
    engine: &Shared,
    slot: &Arc<Slot>,
    (thread, turn): (&Thread, &Turn),
    moment: &mut brief::Moment,
) -> Result<(prompt::Message, Arc<Session>), Refusal> {
    loop {
        let on_its_way = {
            let inner = slot.inner();
            let running = inner.running.as_ref().map(|running| running.session.clone());
            let running = running.filter(|session| session.is_running() && !inner.sent.is_empty());
            let sent = if running.is_some() { inner.sent.as_slice() } else { &[] };
            // A new conversation in place of a lost one receives the last exchanges of the thread.
            let needs_recap = inner.blank && thread.session.is_some() && thread.kind != ThreadKind::Maintain;
            moment.recap = needs_recap && !sent.iter().any(|sent| sent.fills);
            moment.on_its_way = sent.iter().rev().find_map(|sent| sent.read.clone());
            running
        };
        let message = prompt::compose(engine, thread, turn, moment).await?;
        let session = start(engine, slot, thread).await?;
        // A process that ended can have messages that Claude never read, and this one counts on them.
        if on_its_way.is_none_or(|before| Arc::ptr_eq(&before, &session)) {
            return Ok((message, session));
        }
    }
}

/// The process of the thread. It starts if it does not run, or if the thread or the settings give it something else now.
async fn start(engine: &Shared, slot: &Arc<Slot>, thread: &Thread) -> Result<Arc<Session>, Refusal> {
    let limit = Instant::now() + EXIT_WAIT;
    // Without a folder, the refusal comes when a process must start.
    let wanted = launch::compose(engine, thread, false).ok().map(|launch| launch::setup(&launch));
    loop {
        let (session, usable) = {
            let inner = slot.inner();
            let busy = inner.working || inner.background || !inner.sent.is_empty();
            match &inner.running {
                Some(running) => {
                    let is_same = wanted.as_ref().is_none_or(|wanted| *wanted == running.setup);
                    (Some(running.session.clone()), busy || (is_same && !inner.stale))
                }
                None => (None, false),
            }
        };
        match session {
            None => break,
            Some(session) if session.is_running() && usable => return Ok(session),
            Some(session) if session.is_running() => close(slot).await,
            // The pump must first tell how the process ended.
            Some(_) if Instant::now() < limit => tokio::time::sleep(Duration::from_millis(5)).await,
            Some(_) => close(slot).await,
        }
    }
    engine.known.claude_checked().await;
    let lost = slot.inner().lost;
    let mut launch = launch::compose(engine, thread, lost)?;
    let setup = launch::setup(&launch);
    launch.group = engine.memory.open(Heavy::Thread { thread: thread.id.clone() });
    let (session, events) = Session::start(launch).map_err(failed)?;
    let (session, quiet) = (Arc::new(session), Arc::new(AtomicBool::new(false)));
    {
        let mut inner = slot.inner();
        inner.stale = false;
        inner.last_used = Instant::now();
        inner.running = Some(Running { session: session.clone(), setup, quiet: quiet.clone() });
    }
    tokio::spawn(pump::run(engine.clone(), slot.clone(), quiet, events));
    // A new process does not have the link of the one before it.
    if thread.remote.is_wanted() {
        connect(engine, slot, session.clone());
    }
    Ok(session)
}

/// The link works under its old name too, so a refusal is only in the log.
async fn rename(slot: &Slot, session: &Session, title: String) {
    match session.rename(&title).await {
        Ok(()) => slot.inner().named = Some(title),
        Err(error) => tracing::warn!(%error, "claude.ai keeps the old name of the session"),
    }
}

/// Asks the process for Remote Control, once. It answers in some seconds, so nothing waits for it.
fn connect(engine: &Shared, slot: &Arc<Slot>, session: Arc<Session>) {
    if std::mem::replace(&mut slot.inner().remote, true) {
        return;
    }
    let (engine, slot) = (engine.clone(), slot.clone());
    tokio::spawn(async move {
        let title = || engine.thread(&slot.thread).map(|thread| thread.title).unwrap_or_default();
        let name = title();
        let remote = match session.remote_control(true, &name).await {
            Ok(Some(url)) => {
                slot.inner().named = Some(name.clone());
                let now = title();
                if now != name {
                    rename(&slot, &session, now).await;
                }
                Remote::On { url }
            }
            Ok(None) => Remote::Failed { error: "Claude Code gave no link".into() },
            Err(error) => Remote::Failed { error: error.to_string() },
        };
        if !matches!(remote, Remote::On { .. }) {
            slot.inner().remote = false;
        }
        slot.tell(&engine, AgentFact::Remote(remote));
    });
}
