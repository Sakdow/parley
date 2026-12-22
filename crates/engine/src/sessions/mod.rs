//! One `claude` process for each thread that works. It starts with the first message and ends after some idle minutes.

mod alone;
mod launch;
mod pump;

pub use alone::{ask, check, keep_limits, limits};
pub use launch::THREAD_VARIABLE;

use crate::{Shared, failed, forge, prompt};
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
    background: bool,
    /// The tasks of the subagents that work in the background.
    agents: Vec<String>,
    /// The folders or the servers changed. The process must start again before the next message.
    stale: bool,
    stopping: bool,
    /// Claude Code does not have the conversation any more.
    lost: bool,
    last_used: Instant,
    /// Remote Control is on for this process, or on its way.
    remote: bool,
    /// The messages that a turn read before the app knew them. A message of the Claude app can come after its turn.
    unclaimed: HashSet<String>,
    /// The last count of Claude Code.
    weights: Option<ContextUsage>,
    /// The count is not older than the last turn, or it is on its way.
    weighed: bool,
}

struct Running {
    session: Arc<Session>,
    /// The app ends the process itself, so its end is not a fact.
    quiet: Arc<AtomicBool>,
}

struct Sent {
    id: String,
    turn: TurnId,
    taken: bool,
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

    /// A turn reads this message now.
    fn take(&self, engine: &Shared, id: &str) {
        let turn = {
            let mut inner = self.inner();
            let Some(sent) = inner.sent.iter_mut().find(|sent| sent.id == id && !sent.taken) else {
                if !inner.sent.iter().any(|sent| sent.id == id) {
                    inner.unclaimed.insert(id.to_owned());
                }
                return;
            };
            sent.taken = true;
            let turn = sent.turn.clone();
            inner.current = Some(turn.clone());
            turn
        };
        self.tell(engine, AgentFact::Took { turn });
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
        let runs = engine.state().turns.get(&sent.turn).is_some_and(|turn| turn.state == TurnState::Running);
        if runs {
            self.end_stopped(engine);
        } else {
            self.tell(engine, AgentFact::Dropped { turn: sent.turn });
        }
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
                    background: false,
                    agents: Vec::new(),
                    stale: false,
                    stopping: false,
                    lost: false,
                    last_used: Instant::now(),
                    remote: false,
                    unclaimed: HashSet::new(),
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
        let turn = engine.turn(turn)?;
        if !turn.state.is_open() || slot.inner().stopped.contains(&turn.id) {
            slot.inner().stopped.remove(&turn.id);
            return Ok(());
        }
        let mut thread = engine.thread(thread)?;
        if let ThreadKind::Review { pull } = &thread.kind {
            match forge::review_folder(engine, pull).await {
                Ok(cwd) if thread.cwd.as_ref() != Some(&cwd) => {
                    engine.brain.told(Fact::WorktreeReady { thread: thread.id.clone(), cwd }).await?;
                    // Claude Code keeps a conversation for one folder: the new folder starts a new one.
                    let mut inner = slot.inner();
                    (inner.stale, inner.lost) = (true, true);
                    drop(inner);
                    thread = engine.thread(&thread.id)?;
                }
                Ok(_) => {}
                Err(refusal) if matches!(turn.origin, Origin::Review { .. }) => return Err(refusal),
                // The old folder is gone, so the turn has no place to read the pull request. The refusal tells why.
                Err(refusal) if thread.cwd.as_ref().is_some_and(|cwd| !cwd.is_dir()) => return Err(refusal),
                Err(refusal) => tracing::info!(%refusal, "the turn reads the pull request without its worktree"),
            }
        }
        // A new conversation in place of a lost one receives the last exchanges of the thread.
        let recap = slot.inner().lost && thread.session.is_some() && thread.kind == ThreadKind::Work;
        let message = prompt::compose(engine, &thread, &turn, recap).await?;
        let session = start(engine, &slot, &thread).await?;
        let mut inner = slot.inner();
        if inner.stopped.remove(&turn.id) {
            return Ok(());
        }
        let id = session.send(&message.text, &message.images).map_err(failed)?;
        inner.tracker.message(&turn.text);
        inner.sent.push(Sent { id, turn: turn.id, taken: false });
        inner.last_used = Instant::now();
        Ok(())
    }

    #[tracing::instrument(name = "session.interrupt", skip_all, fields(%thread))]
    pub async fn interrupt(&self, engine: &Shared, thread: &ThreadId) -> Result<(), Refusal> {
        let slot = self.slot(engine, thread);
        let session = {
            let mut inner = slot.inner();
            if inner.sent.is_empty() && !inner.working {
                // The message still waits behind a checkpoint or the start of the process.
                let waiting = engine.running_turn(thread);
                inner.stopped.extend(waiting.map(|turn| turn.id));
                None
            } else {
                inner.stopping = true;
                inner.running.as_ref().map(|running| running.session.clone())
            }
        };
        let Some(session) = session else {
            slot.end_stopped(engine);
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
        thread: &ThreadId,
        call: &str,
        allow: bool,
        rule: Option<Value>,
        message: Option<String>,
    ) -> Result<(), Refusal> {
        let late = || Refusal::new(RefusalCode::Expired, "Claude no longer waits for this answer");
        let slot = self.known(thread).ok_or_else(late)?;
        let (permission, session) = {
            let mut inner = slot.inner();
            let permission = inner.asks.remove(call).ok_or_else(late)?;
            (permission, inner.running.as_ref().map(|running| running.session.clone()).ok_or_else(late)?)
        };
        let answer = if allow {
            Answer::Allow { input: None, always: rule }
        } else {
            Answer::deny(message.unwrap_or_else(|| "The user refuses this call. Ask what to do instead.".into()))
        };
        session.answer_permission(&permission, answer).map_err(|_| late())
    }

    pub async fn set_mode(&self, thread: &ThreadId, mode: Mode) -> Result<(), Refusal> {
        match self.known(thread).and_then(|slot| slot.session()) {
            Some(session) => session.set_mode(mode).await.map_err(failed),
            None => Ok(()),
        }
    }

    pub async fn stop_agents(&self, thread: &ThreadId) -> Result<(), Refusal> {
        let Some(slot) = self.known(thread) else { return Ok(()) };
        let (session, agents) = {
            let inner = slot.inner();
            (inner.running.as_ref().map(|running| running.session.clone()), inner.agents.clone())
        };
        let Some(session) = session else { return Ok(()) };
        for task in agents {
            session.stop_task(&task).await.map_err(failed)?;
        }
        Ok(())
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
                inner.remote = false;
                inner.running.as_ref().map(|running| running.session.clone())
            };
            if let Some(session) = session
                && let Err(error) = session.remote_control(false).await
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
            inner.private = Some(Private { text: String::new(), done });
            inner.last_used = Instant::now();
            session.send(&text, &[]).map_err(failed)?;
        }
        let answer = tokio::time::timeout(SUMMARY_WAIT, wait).await;
        slot.inner().private = None;
        let failure = |detail: &str| Refusal::new(RefusalCode::Failed, format!("Claude wrote no summary. {detail}"));
        match answer {
            Ok(Ok(Ok(text))) if !text.trim().is_empty() => Ok(text),
            Ok(Ok(Err(error))) => Err(failure(&error)),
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
    pub async fn forget(&self, thread: &ThreadId) {
        self.close(thread).await;
        if let Some(slot) = self.slots().remove(thread) {
            let _ = std::fs::remove_file(&slot.tracker_file);
        }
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

/// The process of the thread. It starts if it does not run, or if the thread has other folders or servers now.
async fn start(engine: &Shared, slot: &Arc<Slot>, thread: &Thread) -> Result<Arc<Session>, Refusal> {
    let limit = Instant::now() + EXIT_WAIT;
    loop {
        let (session, usable) = {
            let inner = slot.inner();
            let busy = inner.working || inner.background || !inner.sent.is_empty();
            match &inner.running {
                Some(running) => (Some(running.session.clone()), !inner.stale || busy),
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
    let launch = launch::compose(engine, thread, lost)?;
    let (session, events) = Session::start(launch).map_err(failed)?;
    let (session, quiet) = (Arc::new(session), Arc::new(AtomicBool::new(false)));
    {
        let mut inner = slot.inner();
        inner.stale = false;
        inner.last_used = Instant::now();
        inner.running = Some(Running { session: session.clone(), quiet: quiet.clone() });
    }
    tokio::spawn(pump::run(engine.clone(), slot.clone(), quiet, events));
    // A new process does not have the link of the one before it.
    if thread.remote.is_wanted() {
        connect(engine, slot, session.clone());
    }
    Ok(session)
}

/// Asks the process for Remote Control, once. It answers in some seconds, so nothing waits for it.
fn connect(engine: &Shared, slot: &Arc<Slot>, session: Arc<Session>) {
    if std::mem::replace(&mut slot.inner().remote, true) {
        return;
    }
    let (engine, slot) = (engine.clone(), slot.clone());
    tokio::spawn(async move {
        let remote = match session.remote_control(true).await {
            Ok(Some(url)) => Remote::On { url },
            Ok(None) => Remote::Failed { error: "Claude Code gave no link".into() },
            Err(error) => Remote::Failed { error: error.to_string() },
        };
        if !matches!(remote, Remote::On { .. }) {
            slot.inner().remote = false;
        }
        slot.tell(&engine, AgentFact::Remote(remote));
    });
}
