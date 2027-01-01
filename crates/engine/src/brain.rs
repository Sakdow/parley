//! The single writer of the state. It takes one order at a time: it decides, writes, shows, then starts the effects. So
//! two orders never mix, and a window sees nothing that the disk does not have.

use crate::{
    hub::{ClientId, Hub},
    known::Known,
};
use anyhow::Context as _;
use core_logic::{Context, Effect, Fact, Input, Outcome, State, decide};
use protocol::{wire::FromEngine, *};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, PoisonError, RwLock, RwLockReadGuard,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::Duration,
};
use store::{Reader, Store};
use tokio::sync::{mpsc::UnboundedSender, oneshot};

const RETRY: Duration = Duration::from_secs(1);
/// What the engine keeps in memory while the disk refuses to write.
const MAX_LATE: usize = 20_000;

type Answer<T> = Box<dyn FnOnce(Result<T, Refusal>) + Send>;

enum Order {
    Command { id: CommandId, command: Box<Command>, answer: Answer<()> },
    Fact(Box<Fact>, Option<oneshot::Sender<Result<(), Refusal>>>),
    Live(Live),
    Read { query: Query, answer: Answer<Reply> },
    Follow { client: ClientId, seq: u64 },
    EffectDone(i64),
    Purge,
    Stop,
}

/// An effect to run. `stored` is its place in the list of effects that a new start must run again.
#[derive(Debug)]
pub struct Job {
    pub effect: Effect,
    pub stored: Option<i64>,
    /// The last engine stopped before the end of this effect.
    pub again: bool,
}

#[derive(Clone)]
pub struct Brain(Sender<Order>);

impl Brain {
    fn give(&self, order: Order) {
        // The brain is gone only when the engine stops.
        let _ = self.0.send(order);
    }

    pub fn command(&self, id: CommandId, command: Command, answer: impl FnOnce(Result<(), Refusal>) + Send + 'static) {
        self.give(Order::Command { id, command: Box::new(command), answer: Box::new(answer) });
    }

    pub fn tell(&self, fact: Fact) {
        self.give(Order::Fact(Box::new(fact), None));
    }

    /// Waits until the state has the fact.
    pub async fn told(&self, fact: Fact) -> Result<(), Refusal> {
        let (done, wait) = oneshot::channel();
        self.give(Order::Fact(Box::new(fact), Some(done)));
        wait.await.unwrap_or_else(|_| Err(Refusal::new(RefusalCode::Failed, "the engine stops")))
    }

    /// Waits until the brain decides the command.
    pub async fn commanded(&self, command: Command) -> Result<(), Refusal> {
        let (done, wait) = oneshot::channel();
        self.command(CommandId::new(), command, move |result| drop(done.send(result)));
        wait.await.unwrap_or_else(|_| Err(Refusal::new(RefusalCode::Failed, "the engine stops")))
    }

    /// Goes after the changes that came before it.
    pub fn live(&self, live: Live) {
        self.give(Order::Live(live));
    }

    /// For the queries whose answer must agree with the changes around it.
    pub fn read(&self, query: Query, answer: impl FnOnce(Result<Reply, Refusal>) + Send + 'static) {
        self.give(Order::Read { query, answer: Box::new(answer) });
    }

    pub fn follow(&self, client: ClientId, seq: u64) {
        self.give(Order::Follow { client, seq });
    }

    pub fn effect_done(&self, stored: i64) {
        self.give(Order::EffectDone(stored));
    }

    pub fn purge(&self) {
        self.give(Order::Purge);
    }

    pub fn stop(&self) {
        self.give(Order::Stop);
    }
}

pub struct Seat {
    pub store: Store,
    pub state: Arc<RwLock<State>>,
    pub hub: Arc<Hub>,
    pub known: Arc<Known>,
    pub jobs: UnboundedSender<Job>,
    /// The services that follow the repositories and the settings.
    pub seen: UnboundedSender<Vec<Change>>,
}

pub fn read(state: &RwLock<State>) -> RwLockReadGuard<'_, State> {
    state.read().unwrap_or_else(PoisonError::into_inner)
}

/// Loads the state and starts the thread. The first order closes what the last engine left open.
pub fn start(seat: Seat) -> anyhow::Result<(Brain, JoinHandle<()>)> {
    let reader = seat.store.reader()?;
    let mut state = State::default();
    for change in reader.load()? {
        state.apply(&change);
    }
    *seat.state.write().unwrap_or_else(PoisonError::into_inner) = state;
    let seq = seat.store.last_seq()?;
    let again = seat.store.pending_effects()?;
    let (sender, orders) = mpsc::channel();
    let mut work = Work { seat, reader, seq, live: HashMap::new(), late: VecDeque::new(), ids: IdGen::random() };
    let brain = Brain(sender);
    brain.tell(Fact::EngineStarted);
    let thread = std::thread::Builder::new()
        .name("brain".into())
        .spawn(move || {
            for (id, effect) in again {
                work.run_again(id, effect);
            }
            work.run(&orders);
        })
        .context("cannot start the brain")?;
    Ok((brain, thread))
}

struct Work {
    seat: Seat,
    reader: Reader,
    seq: u64,
    /// The text that Claude writes now, for a window that opens the thread in the middle.
    live: HashMap<ThreadId, String>,
    /// The facts that the disk refused. They are in order, so the next ones wait behind them.
    late: VecDeque<Fact>,
    ids: IdGen,
}

impl Work {
    fn run(&mut self, orders: &Receiver<Order>) {
        loop {
            let order = if self.late.is_empty() {
                orders.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                orders.recv_timeout(RETRY)
            };
            match order {
                Ok(Order::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(order) => self.take(order),
                Err(RecvTimeoutError::Timeout) => self.catch_up(),
            }
        }
    }

    fn take(&mut self, order: Order) {
        match order {
            Order::Command { id, command, answer } => answer(self.command(&id, *command)),
            Order::Fact(fact, done) => {
                let result = self.fact(*fact);
                if let Some(done) = done {
                    let _ = done.send(result);
                }
            }
            Order::Live(live) => self.show(live),
            Order::Read { query, answer } => answer(self.answer(query)),
            Order::Follow { client, seq } => self.follow(client, seq),
            Order::EffectDone(id) => {
                if let Err(error) = self.seat.store.effect_done(id) {
                    tracing::error!(code = "brain.effect_done", %error, "The end of an effect was not written");
                }
            }
            Order::Purge => match self.seat.store.purge(Timestamp::now()) {
                Ok(purged) => tracing::info!(?purged, "old data deleted"),
                Err(error) => tracing::error!(code = "brain.purge", %error, "Old data was not deleted"),
            },
            Order::Stop => {}
        }
    }

    fn run_again(&self, id: i64, effect: serde_json::Value) {
        match serde_json::from_value(effect) {
            Ok(effect) => drop(self.seat.jobs.send(Job { effect, stored: Some(id), again: true })),
            // Another program of the shared data wrote it. It stays for that program until the purge.
            Err(error) => tracing::warn!(%error, "an effect of another program is set aside"),
        }
    }

    #[tracing::instrument(skip_all, fields(command = id.as_str()))]
    fn command(&mut self, id: &CommandId, command: Command) -> Result<(), Refusal> {
        match self.seat.store.receipt(id) {
            Ok(Some(result)) => return result,
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "no receipt can be read"),
        }
        let urgent = command.is_urgent();
        // An error about an error would not end.
        let quiet = matches!(command, Command::ReportFault(_));
        self.decide(Input::Command(command), Some(id), urgent, quiet).map_err(|failure| match failure {
            Failure::Refused(refusal) => refusal,
            Failure::NotWritten => Refusal::new(RefusalCode::Failed, "the disk refuses to write. Free some space"),
        })
    }

    fn fact(&mut self, fact: Fact) -> Result<(), Refusal> {
        if !self.late.is_empty() {
            self.keep(fact);
            return Ok(());
        }
        self.hydrate_for(&fact);
        match self.decide(Input::Fact(fact.clone()), None, false, false) {
            Ok(()) => Ok(()),
            Err(Failure::Refused(refusal)) => {
                tracing::debug!(%refusal, "a fact changed nothing");
                Err(refusal)
            }
            Err(Failure::NotWritten) => {
                let detail = "the disk refuses to write. The app keeps the work in memory";
                let refusal = Refusal::new(RefusalCode::Failed, detail);
                self.seat.hub.broadcast(&FromEngine::Live(Live::Trouble { thread: None, refusal }));
                self.keep(fact);
                Ok(())
            }
        }
    }

    fn keep(&mut self, fact: Fact) {
        if self.late.len() < MAX_LATE {
            self.late.push_back(fact);
        }
    }

    /// Tries again what the disk refused.
    fn catch_up(&mut self) {
        while let Some(fact) = self.late.front().cloned() {
            self.hydrate_for(&fact);
            if matches!(self.decide(Input::Fact(fact), None, false, true), Err(Failure::NotWritten)) {
                return;
            }
            self.late.pop_front();
        }
        tracing::info!("the disk writes again");
    }

    /// The state forgets a finished turn. An order about it needs the turn for the time of one decision.
    fn hydrate(&self, id: &TurnId) {
        if read(&self.seat.state).turns.contains_key(id) {
            return;
        }
        if let Ok(Some(turn)) = self.reader.turn(id) {
            let mut state = self.seat.state.write().unwrap_or_else(PoisonError::into_inner);
            state.turns.insert(id.clone(), turn);
        }
    }

    fn hydrate_for(&self, fact: &Fact) {
        match fact {
            Fact::Measured { turn, .. } => self.hydrate(turn),
            Fact::CheckpointMade { checkpoint } => self.hydrate(&checkpoint.turn),
            _ => {}
        }
    }

    #[tracing::instrument(skip_all)]
    fn decide(&mut self, input: Input, id: Option<&CommandId>, urgent: bool, quiet: bool) -> Result<(), Failure> {
        let now = Timestamp::now();
        let decided = decide(&read(&self.seat.state), input, &mut Context { now, ids: &mut self.ids });
        let (result, outcome) = match decided {
            Ok(outcome) => (Ok(()), outcome),
            Err(refusal) => (Err(refusal), Outcome::default()),
        };
        let Outcome { changes, effects } = outcome;
        let lasting: Vec<bool> = effects.iter().map(Effect::survives_restart).collect();
        let stored: Vec<serde_json::Value> = effects
            .iter()
            .zip(&lasting)
            .filter(|(_, lasting)| **lasting)
            .filter_map(|(effect, _)| serde_json::to_value(effect).ok())
            .collect();
        let commit = match self.seat.store.commit(now, id.map(|id| (id, &result)), &changes, &stored) {
            Ok(commit) => commit,
            Err(error) => {
                if quiet {
                    tracing::warn!(%error, "a change was not written");
                } else {
                    tracing::error!(code = "brain.commit", %error, "A change was not written");
                }
                // The user can always stop Claude, also with a full disk.
                for effect in effects.into_iter().filter(|effect| urgent && effect.is_urgent()) {
                    let _ = self.seat.jobs.send(Job { effect, stored: None, again: false });
                }
                return Err(Failure::NotWritten);
            }
        };
        self.publish(commit.seq, changes);
        let mut stored = commit.effects.into_iter();
        for (effect, lasting) in effects.into_iter().zip(lasting) {
            let stored = if lasting { stored.next() } else { None };
            let _ = self.seat.jobs.send(Job { effect, stored, again: false });
        }
        result.map_err(Failure::Refused)
    }

    fn publish(&mut self, seq: u64, changes: Vec<Change>) {
        if changes.is_empty() {
            return;
        }
        {
            let mut state = self.seat.state.write().unwrap_or_else(PoisonError::into_inner);
            for change in &changes {
                state.apply(change);
            }
        }
        self.seq = seq;
        let ended: Vec<(ThreadId, TurnId)> = changes
            .iter()
            .filter_map(|change| match change {
                Change::Turn(turn) if !turn.state.is_open() && self.live.contains_key(&turn.thread) => {
                    Some((turn.thread.clone(), turn.id.clone()))
                }
                _ => None,
            })
            .collect();
        let frame = FromEngine::Changes { seq, changes };
        self.seat.hub.broadcast(&frame);
        for (thread, turn) in ended {
            self.show(Live::TextDone { thread, turn });
        }
        if let FromEngine::Changes { changes, .. } = frame {
            let _ = self.seat.seen.send(changes);
        }
    }

    fn show(&mut self, live: Live) {
        match &live {
            Live::Text { thread, text, .. } => self.live.entry(thread.clone()).or_default().push_str(text),
            Live::TextDone { thread, .. } => drop(self.live.remove(thread)),
            _ => {}
        }
        self.seat.hub.broadcast(&FromEngine::Live(live));
    }

    fn follow(&mut self, client: ClientId, seq: u64) {
        let entries = self.reader.since(seq, self.seq).unwrap_or_else(|error| {
            tracing::error!(code = "brain.journal", %error, "The journal is not readable");
            None
        });
        let Some(entries) = entries else { return self.seat.hub.send(client, &FromEngine::Behind) };
        for (seq, changes) in entries {
            self.seat.hub.send(client, &FromEngine::Changes { seq, changes });
        }
        self.seat.hub.follow(client);
        // These values are not in the journal, so a change between the snapshot and this point has no other way.
        let known = &self.seat.known;
        let mut now = vec![Live::Claude(known.claude()), Live::SettingsFile(known.settings_file())];
        now.extend([Live::Forge(known.forge()), Live::Update(known.update()), Live::Teams(known.teams())]);
        now.extend(known.limits().map(Live::Limits));
        now.extend(known.tracker_read().map(Live::TrackerRead));
        let setup = known.setup();
        if !setup.is_empty() {
            now.push(Live::Setup(setup));
        }
        now.into_iter().for_each(|live| self.seat.hub.send(client, &FromEngine::Live(live)));
    }

    #[tracing::instrument(skip_all)]
    fn answer(&self, query: Query) -> Result<Reply, Refusal> {
        let state = read(&self.seat.state);
        match query {
            Query::Snapshot => Ok(Reply::Snapshot(Box::new(self.snapshot(&state)))),
            Query::Opening { limit } => {
                let workspace = replica::last_workspace(state.workspaces.values());
                let thread = workspace.and_then(|w| replica::latest_thread(state.threads.values(), &w.id));
                let thread = thread.ok_or_else(|| Refusal::new(RefusalCode::NotFound, "no thread opens first"))?;
                let page = self.reader.thread_page(thread.clone(), None, limit).map_err(crate::failed)?;
                let live = self.live.get(&page.thread.id).cloned().unwrap_or_default();
                Ok(Reply::Thread(Box::new(ThreadPage { live, ..page })))
            }
            Query::Thread { thread, before, limit } => {
                let found = state.threads.get(&thread).cloned();
                let found = found.ok_or_else(|| Refusal::new(RefusalCode::NotFound, "this thread does not exist"))?;
                let mut page = self.reader.thread_page(found, before, limit).map_err(crate::failed)?;
                if before.is_none() {
                    page.live = self.live.get(&thread).cloned().unwrap_or_default();
                }
                Ok(Reply::Thread(Box::new(page)))
            }
            Query::Review { pull } => Ok(Reply::Review(ReviewPage {
                messages: state.messages.values().filter(|m| m.pull == pull).cloned().collect(),
            })),
            _ => Err(Refusal::new(RefusalCode::Invalid, "this query does not read the state")),
        }
    }

    fn snapshot(&self, state: &State) -> Snapshot {
        Snapshot {
            seq: self.seq,
            workspaces: state.workspaces.values().cloned().collect(),
            repos: state.repos.values().cloned().collect(),
            threads: state.threads.values().cloned().collect(),
            decisions: state.decisions.values().cloned().collect(),
            pulls: state.pulls.values().cloned().collect(),
            tickets: state.tickets.values().cloned().collect(),
            works: state.works.values().cloned().collect(),
            todos: state.todos.values().cloned().collect(),
            faults: state.faults.values().cloned().collect(),
            settings: state.settings.clone(),
            limits: self.seat.known.limits(),
            claude: self.seat.known.claude(),
            settings_file: self.seat.known.settings_file(),
        }
    }
}

enum Failure {
    Refused(Refusal),
    NotWritten,
}

/// The brain answers these queries between two changes.
pub fn is_read(query: &Query) -> bool {
    matches!(query, Query::Snapshot | Query::Thread { .. } | Query::Opening { .. } | Query::Review { .. })
}
