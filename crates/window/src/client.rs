use crate::startup::{self, Step};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Task};
use jiff::tz::TimeZone;
use protocol::{
    Attachment, Command, CommandId, DebugState, Draft, LanguageState, Live, Problem, ProcessMemory, Query, Refusal,
    RefusalCode, Reply, RepoId, RequestId, SendWhen, Settings, TestState, ThreadId, Timestamp, Turn, TurnState,
    replica::{PullGroup, Replica, Touch},
    wire::{FromEngine, ToEngine},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::Duration,
};
use ui::Edition;

/// What the screens hear. A view draws again only for the news that touch it.
#[derive(Debug, Clone)]
pub enum News {
    /// The whole replica is new.
    Loaded,
    Touch(Touch),
    /// A ticket, a work, a pull request or what all the views show changed. It comes one time for a burst, for the
    /// pages that read all of them again.
    Board,
    Live(Box<Live>),
    Refused(Refusal),
    /// The engine refused a message for this thread. What the user wrote is in [`Client::unsent_messages`].
    Returned(ThreadId),
    Connection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Starting,
    Ready,
    Lost,
    /// The engine of another build ends its work, then this window starts its own.
    Handover(Edition),
    /// The engine of another build has the data. [`Client::claim`] takes them back.
    Elsewhere(Edition),
}

/// An engine that stopped while a window needed it. A stop that another build asked for is none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stop {
    pub since: Timestamp,
    /// The last start that failed.
    pub failure: Option<Failure>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Failure {
    pub why: String,
    /// The end of the log of the engine.
    pub log: Vec<trace::Said>,
    /// The next try is far away, so the user needs to know more.
    pub rests: bool,
}

/// Only the CI gives a release number.
pub fn edition_of(build: &str) -> Edition {
    if ::link::release_number(build).is_some() { Edition::Release } else { Edition::Dev }
}

/// Frames to the engine, and the frames that come back. The link has a thread of its own.
/// The connection to an engine. On each connection, the link sends the [`greeting`] before it says `Connected`.
pub struct Link {
    pub out: Box<dyn Fn(ToEngine)>,
    pub input: async_channel::Receiver<Incoming>,
    pub claim: Box<dyn Fn()>,
}

/// What a window needs before it can show a page: the state, and the thread that it opens on. The link sends it, so
/// the engine answers while the main thread makes the window.
pub fn greeting() -> Vec<ToEngine> {
    let ask = |query| ToEngine::Query { id: RequestId::new(), query };
    vec![ask(Query::Snapshot), ask(Query::Opening { limit: THREAD_PAGE })]
}

#[derive(Debug)]
pub enum Incoming {
    Frame(Box<FromEngine>),
    Connected,
    Lost,
    Failed(Failure),
    Handover(String),
    Elsewhere(String),
    /// This version did not start, and the launcher opens the version before it.
    WentBack(String),
}

type Waiting<T> = async_channel::Sender<Result<T, Refusal>>;

/// The turns that a thread loads at a time.
pub const THREAD_PAGE: u32 = 40;

pub struct Client {
    pub replica: Replica,
    pub connection: Connection,
    pub live: LiveState,
    /// A fixed time, so that an image is always the same.
    pub clock: Option<Timestamp>,
    pub zone: TimeZone,
    /// The build that takes the data when the engine ends the turns that run.
    pub handover: Option<Edition>,
    /// Nothing while an engine answers.
    pub stop: Option<Stop>,
    /// The user stops the work of the engine that this window waits for.
    pub interrupted: bool,
    out: Box<dyn Fn(ToEngine)>,
    claim: Box<dyn Fn()>,
    focused: bool,
    /// The windows of this program.
    windows: u32,
    /// The last measure of this process. The engine keeps it with the memory of the app.
    memory: Option<ProcessMemory>,
    replies: HashMap<RequestId, Waiting<Reply>>,
    input: async_channel::Receiver<Incoming>,
    /// A snapshot of the engine is in the replica.
    loaded: bool,
    /// The number of views that show each thread.
    shown: HashMap<ThreadId, usize>,
    results: HashMap<CommandId, Waiting<()>>,
    /// The link drops what leaves without a connection, so these frames wait for the next one.
    unsent: Vec<ToEngine>,
    /// The messages of the user that the engine did not answer yet.
    sending: Vec<ToEngine>,
    /// The commands whose refusal the view shows in its own place.
    quiet: HashSet<CommandId>,
    /// The last settings that a view sent, until the engine answers.
    changing: Option<(CommandId, Box<Settings>)>,
    /// What the message boxes had when their views closed. The engine keeps only the text of a thread.
    pub unsent_messages: HashMap<Addressee, UnsentMessage>,
    _pump: Task<()>,
}

/// The thread of a message, and the call of its agent when the message goes to a subagent.
pub type Addressee = (ThreadId, Option<String>);

#[derive(Debug, Default)]
pub struct UnsentMessage {
    pub text: String,
    pub attachments: Vec<Attachment>,
}

/// The live events that a screen reads more than one time.
#[derive(Default)]
pub struct LiveState {
    pub problems: BTreeMap<(RepoId, String), Vec<Problem>>,
    pub tests: HashMap<(RepoId, String, u32), TestState>,
    pub debug: HashMap<RepoId, DebugState>,
    pub languages: BTreeMap<(RepoId, String), LanguageState>,
    /// The program that each language needs and its size in megabytes. An install has no name of its own.
    pub tools: HashMap<String, (String, u32)>,
}

impl EventEmitter<News> for Client {}

struct Handle(Entity<Client>);
impl Global for Handle {}

impl Client {
    pub fn install(link: Link, clock: Option<Timestamp>, zone: TimeZone, cx: &mut App) -> Entity<Self> {
        let client = cx.new(|cx| {
            let input = link.input;
            let pump = cx.spawn({
                let input = input.clone();
                async move |this, cx| {
                    while let Ok(first) = input.recv().await {
                        let mut batch = vec![first];
                        while let Ok(next) = input.try_recv() {
                            batch.push(next);
                        }
                        if this.update(cx, |this: &mut Self, cx| this.receive(batch, cx)).is_err() {
                            return;
                        }
                        // Faster than a frame at 144 Hz, and the events of one burst still come together.
                        cx.background_executor().timer(Duration::from_millis(4)).await;
                    }
                }
            });
            Self {
                replica: Replica::default(),
                connection: Connection::Starting,
                live: LiveState::default(),
                clock,
                zone,
                handover: None,
                stop: None,
                interrupted: false,
                out: link.out,
                claim: link.claim,
                focused: false,
                windows: 0,
                memory: None,
                replies: HashMap::new(),
                input: input.clone(),
                loaded: false,
                shown: HashMap::new(),
                results: HashMap::new(),
                unsent: Vec::new(),
                sending: Vec::new(),
                quiet: HashSet::new(),
                changing: None,
                unsent_messages: HashMap::new(),
                _pump: pump,
            }
        });
        cx.set_global(Handle(client.clone()));
        client
    }

    #[tracing::instrument(skip_all, fields(frames = batch.len()))]
    pub(crate) fn receive(&mut self, batch: Vec<Incoming>, cx: &mut Context<Self>) {
        let mut touched: Vec<Touch> = Vec::new();
        for incoming in batch {
            match incoming {
                Incoming::Connected => {
                    startup::mark(Step::Connected);
                    self.connection = Connection::Ready;
                    (self.handover, self.stop, self.interrupted) = (None, None, false);
                    (self.out)(ToEngine::Focus { active: self.focused });
                    (self.out)(ToEngine::Windows { count: self.windows });
                    if let Some(memory) = self.memory.clone() {
                        (self.out)(ToEngine::Memory { memory });
                    }
                    for frame in std::mem::take(&mut self.unsent) {
                        self.send(frame);
                    }
                    cx.emit(News::Connection);
                }
                Incoming::Failed(failure) => {
                    let since = self.stop.as_ref().map_or_else(|| self.now(), |stop| stop.since);
                    self.stop = Some(Stop { since, failure: Some(failure) });
                }
                Incoming::Lost => {
                    self.connection = Connection::Lost;
                    if self.stop.is_none() && self.handover.is_none() {
                        self.stop = Some(Stop { since: self.now(), failure: None });
                    }
                    self.keep_unsent();
                    self.live.languages.clear();
                    let lost = || Refusal::new(RefusalCode::Offline, "the engine stopped");
                    self.replies.drain().for_each(|(_, waiting)| drop(waiting.try_send(Err(lost()))));
                    self.results.drain().for_each(|(_, waiting)| drop(waiting.try_send(Err(lost()))));
                    self.quiet.clear();
                    self.changing = None;
                    cx.emit(News::Connection);
                }
                Incoming::Handover(build) => {
                    self.connection = Connection::Handover(edition_of(&build));
                    self.stop = None;
                    cx.emit(News::Connection);
                }
                Incoming::Elsewhere(build) => {
                    self.connection = Connection::Elsewhere(edition_of(&build));
                    self.stop = None;
                    cx.emit(News::Connection);
                }
                Incoming::WentBack(version) => {
                    tracing::warn!(version, "this version did not start, so the window of the version before it opens");
                    cx.defer(|cx| crate::update::restart(false, cx));
                }
                Incoming::Frame(frame) => self.frame(*frame, &mut touched, cx),
            }
        }
        let is_board = touched.iter().any(is_of_board);
        for touch in touched {
            cx.emit(News::Touch(touch));
        }
        if is_board {
            cx.emit(News::Board);
        }
    }

    fn frame(&mut self, frame: FromEngine, touched: &mut Vec<Touch>, cx: &mut Context<Self>) {
        let mut touch = |touch: Touch| {
            if !touched.contains(&touch) {
                touched.push(touch);
            }
        };
        match frame {
            FromEngine::Changes { seq, changes } => {
                for change in changes {
                    let is_settings = matches!(change, protocol::Change::Settings(_));
                    touch(self.replica.apply(change));
                    if is_settings {
                        let now = &self.replica.settings;
                        self.changing.take_if(|(_, chosen)| chosen.over(now) == *now);
                    }
                }
                self.replica.seq = seq;
            }
            FromEngine::Live(live) => {
                if let Live::Handover { to } = &live {
                    self.handover = Some(edition_of(to));
                    cx.emit(News::Connection);
                }
                if let Some(thread) = self.replica.apply_live(&live) {
                    touch(thread);
                }
                self.keep(&live);
                cx.emit(News::Live(Box::new(live)));
            }
            FromEngine::Reply { id, result } => {
                let result = result.map(|reply| self.absorb(reply, cx));
                if let Some(waiting) = self.replies.remove(&id) {
                    let _ = waiting.try_send(result);
                }
            }
            FromEngine::Ack { id, result } => {
                self.changing.take_if(|(sent, _)| *sent == id);
                if let (Err(refusal), false) = (&result, self.quiet.remove(&id)) {
                    // The editor shows both texts of a change and asks which one to keep. It is no failure.
                    if refusal.code != RefusalCode::Changed {
                        let part = refusal.code.name();
                        tracing::error!(code = "window.refused", part, error = %refusal, "The engine refused a command");
                    }
                    cx.emit(News::Refused(refusal.clone()));
                }
                let sent = self
                    .sending
                    .extract_if(.., |frame| matches!(frame, ToEngine::Command { id: sent, .. } if *sent == id));
                if let (Some(ToEngine::Command { command, .. }), Err(_)) = (sent.last(), &result) {
                    self.give_back(command, cx);
                }
                if let Some(waiting) = self.results.remove(&id) {
                    let _ = waiting.try_send(result);
                }
            }
            FromEngine::Behind => {
                self.request(Query::Snapshot);
            }
            FromEngine::Welcome { .. } | FromEngine::BridgeReply { .. } => {}
        }
    }

    /// The snapshot and the threads go in the replica. The others go to the screen that asked.
    fn absorb(&mut self, reply: Reply, cx: &mut Context<Self>) -> Reply {
        match reply {
            Reply::Snapshot(snapshot) => {
                let seq = snapshot.seq;
                startup::mark(Step::State);
                self.replica.load(*snapshot);
                self.loaded = true;
                (self.out)(ToEngine::Follow { seq });
                self.ask_comments();
                cx.emit(News::Loaded);
                Reply::Snapshot(Box::default())
            }
            Reply::Thread(mut page) => {
                let (turns, steps) = (std::mem::take(&mut page.turns), std::mem::take(&mut page.steps));
                let empty = page.clone();
                page.turns = turns;
                page.steps = steps;
                let thread = self.replica.load_thread(*page);
                startup::mark(Step::Page);
                cx.emit(News::Touch(Touch::Thread(thread)));
                Reply::Thread(empty)
            }
            Reply::Review(page) => {
                let pull = page.messages.first().map(|m| &m.pull);
                let touch = pull.cloned().map(Touch::Pull);
                self.replica.load_review(page);
                if let Some(touch) = touch {
                    cx.emit(News::Touch(touch));
                    cx.emit(News::Board);
                }
                Reply::Review(Default::default())
            }
            reply => reply,
        }
    }

    /// The snapshot has no comments, and the lists count those of each review to read.
    fn ask_comments(&mut self) {
        let pulls = self.replica.pulls_in(PullGroup::ToRead).into_iter().map(|pull| pull.id.clone());
        for pull in pulls.collect::<Vec<_>>() {
            drop(self.request(Query::Review { pull }));
        }
    }

    fn keep(&mut self, live: &Live) {
        match live {
            Live::Problems { repo, path, problems } => {
                let key = (repo.clone(), path.clone());
                if problems.is_empty() {
                    self.live.problems.remove(&key);
                } else {
                    self.live.problems.insert(key, problems.clone());
                }
            }
            Live::Test { repo, path, line, state } => {
                self.live.tests.insert((repo.clone(), path.clone(), *line), state.clone());
            }
            Live::Debug { repo, state } => {
                self.live.debug.insert(repo.clone(), state.clone());
            }
            Live::Language(server) => {
                if let LanguageState::Missing { tool, megabytes, .. } = &server.state {
                    self.live.tools.insert(server.language.clone(), (tool.clone(), *megabytes));
                }
                let key = (server.repo.clone(), server.language.clone());
                self.live.languages.insert(key, server.state.clone());
            }
            _ => {}
        }
    }

    /// Takes the data back from the engine of another build.
    pub fn claim(&self) {
        (self.claim)();
    }

    /// Starts the engine now, and not after the pause of the link.
    pub fn start_again(&mut self, cx: &mut Context<Self>) {
        if let Some(stop) = &mut self.stop {
            stop.failure = None;
        }
        (self.claim)();
        cx.emit(News::Connection);
    }

    /// Stops the engine with the turns that run. While this window waits for the engine of another build, it is that one.
    pub fn interrupt(&mut self, cx: &mut Context<Self>) {
        (self.out)(ToEngine::Shutdown { when_idle: false, by: None });
        self.interrupted = true;
        cx.emit(News::Connection);
    }

    /// A window of this program opens, or closes when `opened` is false.
    pub fn count_window(&mut self, opened: bool) {
        self.windows = if opened { self.windows + 1 } else { self.windows.saturating_sub(1) };
        if self.connection == Connection::Ready {
            (self.out)(ToEngine::Windows { count: self.windows });
        }
    }

    pub fn report_memory(&mut self, memory: ProcessMemory) {
        self.memory = Some(memory.clone());
        if self.connection == Connection::Ready {
            (self.out)(ToEngine::Memory { memory });
        }
    }

    /// Says if a window of this program is in front of the user.
    pub fn focus(&mut self, active: bool) {
        if self.focused != active {
            self.focused = active;
            (self.out)(ToEngine::Focus { active });
        }
    }

    fn request(&mut self, query: Query) -> async_channel::Receiver<Result<Reply, Refusal>> {
        let id = RequestId::new();
        let (sender, receiver) = async_channel::bounded(1);
        self.replies.insert(id.clone(), sender);
        self.send(ToEngine::Query { id, query });
        receiver
    }

    /// Takes now what the engine sent while the window opened, so the first frame shows it.
    pub fn catch_up(&mut self, cx: &mut Context<Self>) {
        let batch: Vec<Incoming> = std::iter::from_fn(|| self.input.try_recv().ok()).collect();
        if !batch.is_empty() {
            self.receive(batch, cx);
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.loaded
    }

    /// A view shows the thread until it calls [`Self::hide`]. The replica keeps the pages of the threads that a view
    /// shows, and forgets the others, so the memory follows the open panes and not all the threads of the day.
    pub fn show(&mut self, thread: &ThreadId) {
        *self.shown.entry(thread.clone()).or_default() += 1;
    }

    pub fn hide(&mut self, thread: &ThreadId) {
        let Some(views) = self.shown.get_mut(thread) else { return };
        *views -= 1;
        if *views == 0 {
            self.shown.remove(thread);
            self.replica.open.remove(thread);
        }
    }

    fn send(&mut self, frame: ToEngine) {
        if self.connection != Connection::Ready {
            return self.unsent.push(frame);
        }
        if matches!(&frame, ToEngine::Command { command: Command::Send(_) | Command::AskStep { .. }, .. }) {
            self.sending.push(frame.clone());
        }
        (self.out)(frame);
    }

    /// The engine is away. What the user did leaves when it is back. A command that a view follows fails in this view.
    /// A message can leave two times, and the engine takes its turn one time.
    fn keep_unsent(&mut self) {
        let results = &self.results;
        let is_followed = |id: &CommandId| results.get(id).is_some_and(|waiting| !waiting.is_closed());
        let sent = self.sending.drain(..).chain(self.unsent.drain(..));
        self.unsent = sent.filter(|frame| matches!(frame, ToEngine::Command { id, .. } if !is_followed(id))).collect();
    }

    fn run(
        &mut self,
        command: Command,
        quiet: bool,
        cx: &mut Context<Self>,
    ) -> async_channel::Receiver<Result<(), Refusal>> {
        self.show_now(&command, cx);
        let id = CommandId::new();
        if quiet {
            self.quiet.insert(id.clone());
        }
        if let Command::UpdateSettings(settings) = &command {
            self.changing = Some((id.clone(), settings.clone()));
        }
        let (sender, receiver) = async_channel::bounded(1);
        self.results.insert(id.clone(), sender);
        self.send(ToEngine::Command { id, command });
        receiver
    }

    /// The engine refused a message, so it leaves the conversation and its words go to the message box.
    fn give_back(&mut self, command: Command, cx: &mut Context<Self>) {
        let (Command::Send(message) | Command::AskStep { message, .. }) = command else { return };
        if let Some(open) = self.replica.open.get_mut(&message.thread) {
            open.turns.retain(|_, turn| turn.id != message.turn);
        }
        let unsent = self.unsent_messages.entry((message.thread.clone(), None)).or_default();
        unsent.text = [std::mem::take(&mut unsent.text), message.text].join("\n\n").trim().to_string();
        unsent.attachments.extend(message.attachments);
        cx.emit(News::Touch(Touch::Thread(message.thread.clone())));
        cx.emit(News::Returned(message.thread));
    }

    /// Shows the result of a frequent command before the answer of the engine.
    fn show_now(&mut self, command: &Command, cx: &mut Context<Self>) {
        if let Command::Draft { thread, text } = command {
            let draft = (!text.trim().is_empty()).then(|| Draft { text: text.clone(), at: self.now() });
            let Some(kept) = self.replica.threads.get_mut(thread) else { return };
            kept.draft = draft;
            return cx.emit(News::Touch(Touch::Thread(thread.clone())));
        }
        let Command::Send(message) = command else { return };
        let now = self.now();
        let Some(open) = self.replica.open.get_mut(&message.thread) else { return };
        let running = open.last_turn().is_some_and(|turn| turn.state.is_open());
        let index = open.turns.keys().next_back().map_or(0, |last| last + 1);
        open.turns.insert(
            index,
            Turn {
                id: message.turn.clone(),
                thread: message.thread.clone(),
                index,
                origin: protocol::Origin::You,
                text: message.text.clone(),
                attachments: message.attachments.clone(),
                state: if running { TurnState::Queued } else { TurnState::Running },
                sent: !running || message.when == SendWhen::Now,
                during: false,
                started_at: now,
                ended_at: None,
                usage: None,
                report: Vec::new(),
                changed: Vec::new(),
                checkpoint: None,
                failure: None,
                reply: None,
                summarized: false,
                step: None,
            },
        );
        cx.emit(News::Touch(Touch::Thread(message.thread.clone())));
    }

    /// The settings with the changes that are on their way. A new change starts from them, so it loses none.
    fn settings(&self) -> &Settings {
        self.changing.as_ref().map_or(&self.replica.settings, |(_, settings)| settings)
    }

    pub fn now(&self) -> Timestamp {
        self.clock.unwrap_or_else(Timestamp::now)
    }
}

fn offline<T>() -> Result<T, Refusal> {
    Err(Refusal::new(RefusalCode::Offline, "the engine did not answer"))
}

/// How a view speaks to the engine.
pub trait Ask {
    fn client(&self) -> Entity<Client>;
    fn replica(&self) -> &Replica;
    /// What a change of the settings starts from. A screen shows the ones of the replica.
    fn settings(&self) -> &Settings;
    fn live(&self) -> &LiveState;
    fn now(&self) -> Timestamp;
    fn zone(&self) -> &TimeZone;
    /// A refusal shows as a notification.
    fn command(&mut self, command: Command);
    fn command_result(&mut self, command: Command) -> Task<Result<(), Refusal>>;
    /// A command whose refusal shows in the view of the user, and not as a notification.
    fn attempt(&mut self, command: Command) -> Task<Result<(), Refusal>>;
    fn ask(&mut self, query: Query) -> Task<Result<Reply, Refusal>>;
}

impl Ask for App {
    fn client(&self) -> Entity<Client> {
        self.global::<Handle>().0.clone()
    }

    fn replica(&self) -> &Replica {
        &self.global::<Handle>().0.read(self).replica
    }

    fn settings(&self) -> &Settings {
        self.global::<Handle>().0.read(self).settings()
    }

    fn live(&self) -> &LiveState {
        &self.global::<Handle>().0.read(self).live
    }

    fn now(&self) -> Timestamp {
        self.global::<Handle>().0.read(self).now()
    }

    fn zone(&self) -> &TimeZone {
        &self.global::<Handle>().0.read(self).zone
    }

    fn command(&mut self, command: Command) {
        self.client().update(self, |client, cx| drop(client.run(command, false, cx)));
    }

    fn command_result(&mut self, command: Command) -> Task<Result<(), Refusal>> {
        let answer = self.client().update(self, |client, cx| client.run(command, false, cx));
        self.background_spawn(async move { answer.recv().await.unwrap_or_else(|_| offline()) })
    }

    fn attempt(&mut self, command: Command) -> Task<Result<(), Refusal>> {
        let answer = self.client().update(self, |client, cx| client.run(command, true, cx));
        self.background_spawn(async move { answer.recv().await.unwrap_or_else(|_| offline()) })
    }

    fn ask(&mut self, query: Query) -> Task<Result<Reply, Refusal>> {
        let answer = self.client().update(self, |client, _| client.request(query));
        self.background_spawn(async move { answer.recv().await.unwrap_or_else(|_| offline()) })
    }
}

fn is_of_board(touch: &Touch) -> bool {
    matches!(touch, Touch::Shell | Touch::Pull(_) | Touch::Ticket(_) | Touch::Work(_))
}

/// True if the news is about this thread, or about the object that all the views show.
pub fn about(news: &News, thread: &ThreadId) -> bool {
    match news {
        News::Loaded => true,
        News::Touch(Touch::Thread(id)) => id == thread,
        News::Touch(Touch::Shell) => true,
        _ => false,
    }
}
