//! An engine without a process, a disk or a network. It answers a window with the real rules of `core`
//! and with a false Claude, so the images, the scripts and the tests of the interface play real cases.
//!
//! [`Demo::handle`] takes a frame and gives the answers. [`Demo::tick`] gives what comes later: the text
//! of Claude, the end of a turn, the end of the delay before a send.

mod answers;
mod claude;
mod copies;
mod debugger;
mod diff;
mod disk;
mod names;
mod outside;
mod scene;
mod texts;
mod tracker;

use answers::answer_changed;
use core_logic::{Again, AgentFact, Context, Effect, Fact, Input, State, decide};
use protocol::{wire::*, *};
pub use scene::{Moment, map};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
    time::Duration,
};

/// Thursday 17 December 2026 at 14:17 in Paris.
pub const NOW: Timestamp = Timestamp(1_797_513_420_000);
pub const ZONE: &str = "Europe/Paris";
// rules: allow(product) the demo shows the folder that `link::FOLDER` names, and `demo` does not depend on `link`
/// The folder of the settings of the false user.
const CONFIG: &str = "/home/you/.config/parley";

pub struct Demo {
    state: State,
    pages: BTreeMap<ThreadId, ThreadPage>,
    pub limits: Limits,
    ids: IdGen,
    seq: u64,
    now: Timestamp,
    later: VecDeque<(Timestamp, Later)>,
    disk: disk::Disk,
    texts: texts::Texts,
    debugger: debugger::Debugger,
    pub twist: Twist,
    pub claude: ClaudeHealth,
    pub setup: Vec<SetupItem>,
    /// The threads whose servers start again, and when they did.
    reloads: BTreeMap<ThreadId, Option<Timestamp>>,
    /// The decisions that have their answer. The state keeps only the others.
    closed: BTreeMap<DecisionId, Decision>,
    /// What people wrote on each pull request.
    talks: BTreeMap<PullId, Vec<Talk>>,
    /// The folders of the repositories, those of one repository together.
    pub copies: Vec<RepoCopy>,
}

/// What a screen or a test changes in the answers of the engine.
#[derive(Default)]
pub struct Twist {
    pub diff: Option<Vec<FileDiff>>,
    pub map: Option<ArchMap>,
    /// Each send fails with this reason.
    pub send_fails: Option<String>,
    /// Each merge and each close fails with this reason.
    pub end_fails: Option<String>,
    /// The forge does not answer since this time.
    pub offline: Option<Timestamp>,
    /// The diff never comes.
    pub no_diff: Option<Refusal>,
    /// A pasted link gives no pull request.
    pub link_fails: Option<Refusal>,
    /// Claude reads the source of the app and finds no cause.
    pub no_cure: bool,
    /// Changes the plan that the engine gives.
    pub plan: Option<fn(&mut DeliveryPlan)>,
    /// The step of a delivery that fails, and the reason that the engine gives.
    pub step_fails: Option<(DeliveryKind, String)>,
    /// The forge has no CI for the commit.
    pub no_check: bool,
    /// The language server of the files. `None` says nothing.
    pub server: Option<LanguageState>,
    /// An install of a program fails with this reason.
    pub no_install: Option<String>,
    /// What the next check of Claude Code finds.
    pub check: Option<ClaudeHealth>,
    /// The whole texts of the outputs that the engine keeps apart, by their hash.
    pub blobs: BTreeMap<String, String>,
    /// A server of tools does not start.
    pub no_charts: bool,
    /// The process of a thread does not start again.
    pub no_reload: Option<Refusal>,
    /// More folders with the same files, for a search with many results.
    pub copies: u32,
    /// The folder of a repository is gone. The engine found these folders with the same history.
    pub moved: Option<(RepoId, Vec<PathBuf>)>,
    /// The texts of the app never come.
    pub no_prompts: Option<Refusal>,
    /// The forge does not give what people wrote on a pull request.
    pub no_talks: Option<Refusal>,
    /// The forge refuses each answer with this reason.
    pub answer_fails: Option<Refusal>,
    /// The tracker refuses each read, each search and each write with this reason.
    pub tracker_fails: Option<Refusal>,
}

/// The time that the forge takes to answer.
const FORGE: Duration = Duration::from_millis(400);
/// The time that a step of a delivery takes.
const SEND: Duration = Duration::from_millis(500);
const CHECKS: Duration = Duration::from_millis(2_500);

/// What happens after a delay.
enum Later {
    Fact(Box<Fact>),
    Live(Box<Live>),
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

impl Demo {
    pub fn new() -> Self {
        let mut demo = Self::empty();
        scene::fill(&mut demo);
        demo.setup = scene::setup();
        demo.copies = copies::fill();
        demo
    }

    /// A new computer: Git has no identity, the forge has no token and the languages have no program.
    pub fn unset() -> Self {
        let mut demo = Self::new();
        demo.setup = scene::unset();
        demo
    }

    /// The scene where a thread has almost no context left.
    pub fn full_context() -> Self {
        let mut demo = Self::new();
        scene::full_context(&mut demo);
        demo
    }

    /// Two questions of Claude wait for the user.
    pub fn asking() -> Self {
        let mut demo = Self::new();
        scene::asks(&mut demo);
        demo
    }

    /// The same kind of conversation, with a question that waits in the message box.
    pub fn trip() -> Self {
        let mut demo = Self::new();
        scene::trip(&mut demo);
        demo
    }

    /// The agents of a work, with a profile, a step and a list of the user.
    pub fn at_work() -> Self {
        let mut demo = Self::new();
        scene::at_work(&mut demo);
        demo
    }

    /// Claude works on a ticket.
    pub fn on_ticket(moment: Moment) -> Self {
        let mut demo = Self::new();
        scene::on_ticket(&mut demo, moment);
        demo
    }

    /// Claude asks the user in the middle of its plan of a ticket.
    pub fn held_on_ticket() -> Self {
        let mut demo = Self::new();
        scene::held(&mut demo);
        demo
    }

    /// Claude works on many tickets, each one at another step.
    pub fn on_tickets() -> Self {
        let mut demo = Self::on_ticket(Moment::Review);
        scene::others(&mut demo);
        demo
    }

    /// The folder of a repository is gone, and a message of its thread did not leave.
    pub fn moved() -> Self {
        let mut demo = Self::new();
        scene::moved(&mut demo);
        demo
    }

    /// A plan waits for the user.
    pub fn proposed_plan() -> Self {
        let mut demo = Self::new();
        scene::proposed_plan(&mut demo);
        demo
    }

    /// A command fails in the middle of a turn.
    pub fn failed_command() -> Self {
        let mut demo = Self::new();
        scene::failed_command(&mut demo);
        demo
    }

    /// Claude reads files outside the repositories.
    pub fn read_files() -> Self {
        let mut demo = Self::new();
        scene::read_files(&mut demo);
        demo
    }

    /// A thread follows a plan and runs a command.
    pub fn live() -> Self {
        let mut demo = Self::new();
        scene::live(&mut demo);
        demo
    }

    /// Four subagents share a task. Two of them still work.
    pub fn team() -> Self {
        let mut demo = Self::new();
        scene::team(&mut demo);
        demo
    }

    /// The thread is open in the Claude app, and a message comes from there.
    pub fn remote() -> Self {
        let mut demo = Self::new();
        scene::remote(&mut demo);
        demo
    }

    /// Two messages wait for the end of the turn of `live`.
    pub fn queued() -> Self {
        let mut demo = Self::new();
        scene::queued(&mut demo);
        demo
    }

    /// A message waits in the message box of a thread that is not open.
    pub fn drafted() -> Self {
        let mut demo = Self::new();
        scene::drafted(&mut demo);
        demo
    }

    /// A thread of 1,000 turns and 10,000 steps, beside the scene.
    pub fn long() -> Self {
        let mut demo = Self::new();
        scene::long(&mut demo, 1_000);
        demo
    }

    /// The first start of the app: no workspace, no thread.
    pub fn empty() -> Self {
        Self {
            state: State::default(),
            pages: BTreeMap::new(),
            limits: scene::limits(),
            ids: IdGen::sequence(),
            seq: 1,
            now: NOW,
            later: VecDeque::new(),
            disk: disk::Disk::default(),
            texts: texts::changed(),
            debugger: debugger::Debugger::default(),
            twist: Twist::default(),
            claude: ClaudeHealth {
                path: Some("/usr/bin/claude".into()),
                version: Some("2.1.348".into()),
                wanted: "2.1".into(),
                ok: true,
                models: scene::models(),
                login: Login::Fine,
            },
            setup: scene::first_start(),
            reloads: BTreeMap::new(),
            closed: BTreeMap::new(),
            talks: BTreeMap::new(),
            copies: Vec::new(),
        }
    }

    pub fn handle(&mut self, frame: ToEngine) -> Vec<FromEngine> {
        match frame {
            ToEngine::Hello { .. } => {
                vec![FromEngine::Welcome { version: VERSION, engine: "demo".into(), pid: 0 }]
            }
            ToEngine::Follow { .. } => vec![
                FromEngine::Live(Live::Setup(self.setup.clone())),
                FromEngine::Live(Live::Forge(self.forge_read())),
            ],
            ToEngine::Focus { .. }
            | ToEngine::Shutdown { .. }
            | ToEngine::Bridge { .. }
            | ToEngine::Windows { .. }
            | ToEngine::Memory { .. } => Vec::new(),
            ToEngine::Query { id, query } => {
                let opened = match &query {
                    Query::File { repo, path, .. } => Some((repo.clone(), path.clone())),
                    _ => None,
                };
                let mut frames = vec![FromEngine::Reply { id, result: self.answer(query) }];
                if let Some((repo, path)) = opened {
                    frames.extend(self.language(&repo));
                    frames.push(self.problems(repo, path));
                }
                frames
            }
            ToEngine::Command { id, command } => {
                if let Command::Send(message) = &command {
                    self.sent(&message.thread);
                }
                let (mut frames, result) =
                    self.outside(&command).unwrap_or_else(|| self.decide(Input::Command(command)));
                frames.push(FromEngine::Ack { id, result });
                frames
            }
        }
    }

    /// Moves the clock. The caller sends the frames to the window.
    pub fn tick(&mut self, time: Duration) -> Vec<FromEngine> {
        self.now = self.now + time;
        let mut frames = Vec::new();
        while self.later.front().is_some_and(|(at, _)| *at <= self.now) {
            let Some((_, later)) = self.later.pop_front() else { break };
            match later {
                Later::Fact(fact) => frames.extend(self.decide(Input::Fact(*fact)).0),
                Later::Live(live) => {
                    if let Live::Text { thread, text, .. } = &*live
                        && let Some(page) = self.pages.get_mut(thread)
                    {
                        page.live.push_str(text);
                    }
                    if let Live::Claude(health) = &*live {
                        self.claude = health.clone();
                    }
                    frames.push(FromEngine::Live(*live));
                }
            }
        }
        frames
    }

    /// True if something comes later.
    pub fn is_busy(&self) -> bool {
        !self.later.is_empty()
    }

    fn after(&mut self, delay: Duration, later: Later) {
        let at = self.now + delay;
        let index = self.later.partition_point(|(other, _)| *other <= at);
        self.later.insert(index, (at, later));
    }

    fn decide(&mut self, input: Input) -> (Vec<FromEngine>, Result<(), Refusal>) {
        let mut cx = Context { now: self.now, ids: &mut self.ids };
        match decide(&self.state, input, &mut cx) {
            Err(refusal) => (Vec::new(), Err(refusal)),
            Ok(outcome) => {
                for change in &outcome.changes {
                    self.put(change.clone());
                }
                self.seq += 1;
                let mut frames = vec![FromEngine::Changes { seq: self.seq, changes: outcome.changes }];
                for effect in outcome.effects {
                    frames.extend(self.run(effect));
                }
                (frames, Ok(()))
            }
        }
    }

    /// Puts an object in the state, so a screen can start from a case that the scene does not have.
    pub fn put(&mut self, change: Change) {
        self.state.apply(&change);
        let thread = match &change {
            Change::Thread(thread) => {
                let page = self.pages.entry(thread.id.clone()).or_insert_with(|| answers::empty_page(thread.clone()));
                page.thread = thread.clone();
                return;
            }
            Change::Turn(turn) => turn.thread.clone(),
            Change::Step(step) => step.thread.clone(),
            Change::Checkpoint(checkpoint) => checkpoint.thread.clone(),
            Change::Delivery(delivery) => delivery.thread.clone(),
            Change::Post(post) => {
                let asks = self.state.questions_of(&post.thread);
                if let Some(thread) = self.state.threads.get_mut(&post.thread) {
                    thread.asks.clone_from(&asks);
                }
                if let Some(page) = self.pages.get_mut(&post.thread) {
                    page.thread.asks = asks;
                }
                post.thread.clone()
            }
            Change::TurnGone(thread, turn) => {
                if let Some(page) = self.pages.get_mut(thread) {
                    page.turns.retain(|old| old.id != *turn);
                    page.steps.retain(|step| step.turn != *turn);
                }
                return;
            }
            Change::Decision(decision) => {
                match decision.is_live() {
                    true => self.closed.remove(&decision.id),
                    false => self.closed.insert(decision.id.clone(), decision.clone()),
                };
                return;
            }
            _ => return,
        };
        let Some(page) = self.pages.get_mut(&thread) else { return };
        fn set<T>(list: &mut Vec<T>, item: T, same: impl Fn(&T, &T) -> bool) {
            match list.iter().position(|old| same(old, &item)) {
                Some(index) => list[index] = item,
                None => list.push(item),
            }
        }
        match change {
            Change::Turn(turn) => set(&mut page.turns, turn, |a, b| a.id == b.id),
            Change::Step(step) => set(&mut page.steps, step, |a, b| a.id == b.id),
            Change::Checkpoint(checkpoint) => set(&mut page.checkpoints, checkpoint, |a, b| a.id == b.id),
            Change::Delivery(delivery) => set(&mut page.deliveries, delivery, |a, b| a.id == b.id),
            Change::Post(post) => set(&mut page.posts, post, |a, b| a.id == b.id),
            _ => {}
        }
    }

    fn forge_read(&self) -> ServiceRead {
        let refusal = |_| Refusal::new(RefusalCode::Offline, "no answer from the forge");
        ServiceRead { at: self.twist.offline.or(Some(self.now)), refusal: self.twist.offline.map(refusal) }
    }

    fn find_pull(&mut self, url: String) {
        let missing = || Refusal::new(RefusalCode::NotFound, "404: the pull request does not exist");
        let known = self.state.pulls.values().find(|pull| pull.url == url).cloned();
        let found = match (self.twist.link_fails.clone(), known) {
            (Some(refusal), _) => Err(refusal),
            (None, Some(known)) => Ok(known),
            (None, None) => scene::found(&url).ok_or_else(missing),
        };
        let found = found.map(|pull| {
            let id = pull.id.clone();
            self.after(FORGE, Later::Fact(Box::new(Fact::PullSeen { pull, notice: None, workspace: None })));
            id
        });
        self.after(FORGE, Later::Live(Box::new(Live::LinkRead { url, found })));
    }

    /// The answer goes under its discussion, or at the end of the conversation.
    fn answer_talk(&mut self, pull: PullId, place: Option<TalkPlace>, body: String) {
        let url = self.state.pulls.get(&pull).map(|pull| pull.url.clone()).unwrap_or_default();
        let result = match self.twist.answer_fails.clone() {
            Some(refusal) => Err(refusal),
            None => {
                let talks = self.talks.entry(pull.clone()).or_default();
                let id = 9_500 + talks.iter().map(|talk| talk.remarks.len() as u64).sum::<u64>();
                let url = format!("{url}#issuecomment-{id}");
                let remark = Remark { id, author: "you".into(), body, at: self.now, url, verdict: None, mine: true };
                match talks.iter_mut().find(|talk| place.is_some() && talk.place == place) {
                    Some(talk) => {
                        talk.remarks.push(remark);
                        talk.waits = false;
                    }
                    None => {
                        talks.iter_mut().filter(|talk| talk.place.is_none()).for_each(|talk| talk.waits = false);
                        talks.push(Talk { place: place.clone(), remarks: vec![remark], resolved: false, waits: false });
                    }
                }
                Ok(())
            }
        };
        self.after(FORGE, Later::Live(Box::new(Live::Answered { pull, place, result })));
    }

    fn run(&mut self, effect: Effect) -> Vec<FromEngine> {
        let fact = match effect {
            Effect::Prompt { thread, turn } => {
                self.false_claude(thread, turn);
                return Vec::new();
            }
            Effect::Interrupt { thread } => {
                self.later.retain(|(_, later)| match later {
                    Later::Fact(fact) => !matches!(&**fact, Fact::Agent { thread: id, .. } if *id == thread),
                    Later::Live(live) => !matches!(&**live, Live::Text { thread: id, .. } if *id == thread),
                });
                claude::end(&thread, true)
            }
            Effect::Show { thread, target } => return vec![FromEngine::Live(Live::Show { thread, target })],
            Effect::Hold { pull, at } => {
                let delay = at.since(self.now);
                self.after(delay, Later::Fact(Box::new(Fact::HoldElapsed { pull })));
                return Vec::new();
            }
            Effect::HoldEnd { pull, at } => {
                self.after(at.since(self.now), Later::Fact(Box::new(Fact::EndElapsed { pull })));
                return Vec::new();
            }
            Effect::EndPull { pull, .. } if self.twist.end_fails.is_some() => {
                Fact::EndFailed { pull, reason: self.twist.end_fails.clone().unwrap_or_default() }
            }
            Effect::EndPull { pull, how } => Fact::PullEnded { pull, how },
            Effect::AskReviewer { pull, login } => {
                let Some(known) = self.state.pulls.get(&pull) else { return Vec::new() };
                let mut pull = known.clone();
                pull.reviewers.push(Reviewer { login, state: ReviewerState::Asked, at: None, old: false });
                Fact::PullSeen { pull, notice: None, workspace: None }
            }
            Effect::HoldAnswer { decision, at } => {
                let text = self.state.decisions.get(&decision).map(answer_changed).unwrap_or_default();
                let delay = at.since(self.now);
                self.after(delay, Later::Fact(Box::new(Fact::AnswerHeld { decision, text })));
                return Vec::new();
            }
            Effect::SendReview { pull, messages } if self.twist.send_fails.is_some() => {
                Fact::SendFailed { pull, messages, reason: self.twist.send_fails.clone().unwrap_or_default() }
            }
            Effect::PollPulls => {
                self.twist.offline = None;
                let read = self.forge_read();
                self.after(FORGE, Later::Live(Box::new(Live::Forge(read))));
                return Vec::new();
            }
            Effect::FindPull { url } => {
                self.find_pull(url);
                return Vec::new();
            }
            Effect::AnswerTalk { pull, place, text } => {
                self.answer_talk(pull, place, text);
                return Vec::new();
            }
            Effect::SendReview { pull, messages } => {
                let sent = messages.into_iter().zip(501..).collect();
                Fact::MessagesSent { pull, sent }
            }
            Effect::TakeBack { pull, remote } => Fact::TakenBack { pull, remotes: vec![remote] },
            Effect::Shorten { message } => {
                let text = self.state.messages.get(&message).map(|m| m.text.clone()).unwrap_or_default();
                let text = text.split_inclusive(". ").next().unwrap_or(&text).trim().to_string();
                Fact::Shortened { message, text }
            }
            Effect::Deliver { delivery, plan } => {
                self.deliver(&delivery, &plan);
                return Vec::new();
            }
            Effect::Ship { thread, .. } => {
                let plan = self.plan(thread);
                return self.decide(Input::Command(Command::Deliver(plan))).0;
            }
            Effect::Summarize { thread } => {
                Fact::Summarized { thread, summary: "The node reads the whole page. Tests remain.".into() }
            }
            Effect::WriteRule { rule, text, .. } => {
                self.disk.put(&rule.path, &text);
                return self.written(&rule.repo, vec![rule.path]);
            }
            Effect::FixStale { line, text } => {
                self.disk.replace(&line.path, &line.text, &text);
                return self.written(&line.repo, vec![line.path]);
            }
            Effect::RevertBlock { checkpoint, block, .. } => {
                // The watcher of the files sees the change after the note.
                let changed = Live::FilesChanged { repo: block.repo.clone(), paths: vec![block.path.clone()] };
                self.after(Duration::from_millis(320), Later::Live(Box::new(changed)));
                Fact::Restored { checkpoint, files: 1, block: Some(block) }
            }
            Effect::Rewind { thread, turn, text, .. } => self.rewound(thread, &turn, text),
            Effect::Branch { id, thread, turn } => {
                let index = self.page_turn(&thread, &turn).map_or(0, |turn| turn.index);
                Fact::Branched { at: format!("said_{thread}"), id, thread, turn: index, answered: index }
            }
            Effect::StoreToken { token } => Fact::TokenStored { present: !token.is_empty() },
            Effect::Remote { thread, on: true } => {
                let url = format!("https://claude.ai/code/session_{thread}");
                Fact::Agent { thread, fact: AgentFact::Remote(Remote::On { url }) }
            }
            Effect::OpenRepo { workspace, path } => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let repo =
                    Repo { id: RepoId::from(format!("repo_{name}")), name, path, slug: None, parent: None, root: None };
                Fact::RepoOpened { workspace, repo }
            }
            Effect::KeepImage { workspace, slot, source } => Fact::ImageKept { workspace, slot, file: source },
            Effect::MoveRepo { repo, path } => {
                let Some(old) = self.state.repos.get(&repo).cloned() else { return Vec::new() };
                self.twist.moved = None;
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                Fact::RepoRead { repo: Repo { name, path, ..old } }
            }
            other => match self.run_tracker(other) {
                Some(fact) => fact,
                None => return Vec::new(),
            },
        };
        self.after(Duration::from_millis(300), Later::Fact(Box::new(fact)));
        Vec::new()
    }

    fn page_turn(&self, thread: &ThreadId, turn: &TurnId) -> Option<&Turn> {
        self.pages.get(thread)?.turns.iter().find(|old| old.id == *turn)
    }

    /// The turns from the one that goes first. The conversation keeps the turns before it.
    fn rewound(&self, thread: ThreadId, turn: &TurnId, text: Option<String>) -> Fact {
        let old = self.page_turn(&thread, turn);
        let attachments = old.map(|turn| turn.attachments.clone()).unwrap_or_default();
        let next = text.map(|text| Again { text, attachments, step: None });
        let Some(index) = old.map(|turn| turn.index) else {
            return Fact::Rewound { thread, at: None, dropped: Vec::new(), next, stay: Vec::new() };
        };
        let first_gone = if next.is_none() { index + 1 } else { index };
        let turns = self.pages.get(&thread).map(|page| page.turns.as_slice()).unwrap_or_default();
        let dropped = turns.iter().filter(|turn| turn.index >= first_gone).map(|turn| turn.id.clone()).collect();
        let at = turns.iter().any(|turn| turn.index < first_gone).then(|| format!("said_{thread}"));
        Fact::Rewound { thread, at, dropped, next, stay: Vec::new() }
    }

    fn plan(&self, thread: ThreadId) -> DeliveryPlan {
        let mut plan = scene::plan(thread);
        if let Some(change) = self.twist.plan {
            change(&mut plan);
        }
        let is_late = plan.risks.iter().any(|risk| matches!(risk, DeliveryRisk::NotTested { .. }));
        let minutes = if is_late { 40 } else { 6 };
        DeliveryPlan { tested: Some(Timestamp(self.now.0 - minutes * 60_000)), ..plan }
    }

    fn deliver(&mut self, delivery: &DeliveryId, plan: &DeliveryPlan) {
        let Some(steps) = self.state.deliveries.get(delivery).map(|d| d.steps.clone()) else { return };
        let mut start = Duration::ZERO;
        for (index, step) in steps.iter().enumerate() {
            let fails = self.twist.step_fails.clone().filter(|(kind, _)| *kind == step.kind);
            let pulls = "https://git.atelier.test/atelier/nodes/pulls/4";
            let detail = match step.kind {
                DeliveryKind::Commit => "4f2a91c03b".to_string(),
                DeliveryKind::Parent => "b81d07e6f2".to_string(),
                DeliveryKind::Push => plan.repos.first().map(|r| r.branch.clone()).unwrap_or_default(),
                DeliveryKind::Pull => pulls.to_string(),
                DeliveryKind::Follow if fails.is_some() => format!("{pulls}/checks"),
                DeliveryKind::Follow if self.twist.no_check => "no_check".into(),
                DeliveryKind::Follow => "3".into(),
            };
            let stops = fails.is_some();
            let checks = match &fails {
                Some((_, reason)) => Some(scene::ran(Some(Err(reason)))),
                None if self.twist.no_check => None,
                None => Some(scene::ran(Some(Ok(())))),
            };
            let (end, failure) = match fails {
                Some((DeliveryKind::Follow, reason)) => {
                    let failure = DeliveryFailure::CheckFailed { name: reason.clone(), detail: String::new() };
                    (DeliveryState::Failed { reason }, Some(failure))
                }
                Some((_, reason)) => {
                    let failure = DeliveryFailure::Git { output: reason.clone() };
                    (DeliveryState::Failed { reason }, Some(failure))
                }
                None => (DeliveryState::Done, None),
            };
            let took = if step.kind == DeliveryKind::Follow { CHECKS } else { SEND };
            let opened = self.state.pulls.values().find(|pull| pull.url == pulls).cloned();
            if step.kind == DeliveryKind::Follow
                && let Some(pull) = opened
            {
                for (at, checks) in [(start, Some(scene::ran(None))), (start + took, checks)] {
                    let pull = Pull { checks, ..pull.clone() };
                    self.after(at, Later::Fact(Box::new(Fact::PullSeen { pull, notice: None, workspace: None })));
                }
            }
            let begins = (start, DeliveryState::Running, String::new(), None);
            for (at, state, detail, failure) in [begins, (start + took, end, detail, failure)] {
                let (delivery, step) = (delivery.clone(), index as u32);
                let fact = Fact::DeliveryMoved { delivery, step, state, detail, failure };
                self.after(at, Later::Fact(Box::new(fact)));
            }
            if stops {
                return;
            }
            start += took;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(demo: &mut Demo) -> Snapshot {
        match demo.handle(ToEngine::Query { id: RequestId::new(), query: Query::Snapshot }).remove(0) {
            FromEngine::Reply { result: Ok(Reply::Snapshot(snapshot)), .. } => *snapshot,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_scene_has_each_kind_of_work() {
        let snapshot = snapshot(&mut Demo::new());
        assert!(snapshot.threads.iter().any(Thread::is_review));
        assert!(snapshot.threads.iter().any(|t| t.kind == ThreadKind::Maintain));
        assert!(snapshot.faults.iter().any(|f| f.cure.is_some()));
        assert!(snapshot.decisions.iter().any(Decision::is_open));
        assert_eq!(snapshot.workspaces.len(), 2);
    }

    #[test]
    fn claude_answers_a_message() {
        let mut demo = Demo::new();
        let thread = ThreadId::from("th_spec");
        let turn = TurnId::new();
        let send = Command::Send(Outgoing {
            thread: thread.clone(),
            turn: turn.clone(),
            text: "Continue".into(),
            attachments: Vec::new(),
            when: SendWhen::Now,
        });
        let frames = demo.handle(ToEngine::Command { id: CommandId::new(), command: send });
        assert!(matches!(frames.last(), Some(FromEngine::Ack { result: Ok(()), .. })));
        let mut live = 0;
        for _ in 0..400 {
            live += demo.tick(Duration::from_millis(50)).iter().filter(|f| matches!(f, FromEngine::Live(_))).count();
        }
        assert!(live > 3 && !demo.is_busy());
        let page = &demo.pages[&thread];
        assert_eq!(page.turns.iter().find(|t| t.id == turn).map(|t| t.state.clone()), Some(TurnState::Done));
        assert!(page.steps.iter().any(|s| s.turn == turn && matches!(s.body, StepBody::Say { .. })));
    }

    #[test]
    fn a_work_goes_from_its_plan_to_its_end() {
        let mut demo = Demo::on_ticket(Moment::Plan);
        for step in ["plan", "pr"] {
            for _ in 0..600 {
                demo.tick(Duration::from_millis(100));
            }
            let work = &demo.state.works[&WorkId::from("work_214")];
            assert_eq!(work.now().map(|now| (now.key.as_str(), now.state)), Some((step, StepState::Asks)));
            let go = Command::GoOn { work: "work_214".into(), note: String::new() };
            demo.handle(ToEngine::Command { id: CommandId::new(), command: go });
        }
        let work = &demo.state.works[&WorkId::from("work_214")];
        assert!(work.is_done() && !work.is_left());
        assert!(work.steps.iter().all(|step| step.result.is_some()));
    }

    #[test]
    fn a_review_goes_after_its_delay() {
        let mut demo = Demo::new();
        let message = MessageId::from("rm_text");
        let keep = Command::KeepMessages { messages: vec![message.clone()] };
        for command in [keep, Command::SendReview { pull: "pr_7".into() }] {
            demo.handle(ToEngine::Command { id: CommandId::new(), command });
        }
        assert!(matches!(demo.state.messages[&message].state, MessageState::Held { .. }));
        demo.tick(Duration::from_secs(2));
        assert!(matches!(demo.state.messages[&message].state, MessageState::Held { .. }));
        demo.tick(Duration::from_secs(4));
        demo.tick(Duration::from_secs(1));
        assert!(matches!(demo.state.messages[&message].state, MessageState::Sent { .. }));
    }
}
