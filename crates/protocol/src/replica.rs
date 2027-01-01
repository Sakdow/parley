//! The copy of the state that a window holds. It applies the changes of the engine and answers the
//! questions of the screens. It has no GPUI type, so the tests run without a window.

use crate::*;
use std::collections::{BTreeMap, HashMap};

/// The workspace that the user opened last.
pub fn last_workspace<'a>(workspaces: impl Iterator<Item = &'a Workspace>) -> Option<&'a Workspace> {
    workspaces.max_by_key(|workspace| workspace.opened_at)
}

/// The thread that a window of the workspace shows first: the last one that changed, out of the archive and the reviews.
pub fn latest_thread<'a>(threads: impl Iterator<Item = &'a Thread>, workspace: &WorkspaceId) -> Option<&'a Thread> {
    threads.filter(|t| &t.workspace == workspace && !t.archived && !t.is_review()).max_by_key(|t| t.updated_at)
}

#[derive(Debug, Default)]
pub struct Replica {
    pub seq: u64,
    pub workspaces: BTreeMap<WorkspaceId, Workspace>,
    pub repos: BTreeMap<RepoId, Repo>,
    pub threads: BTreeMap<ThreadId, Thread>,
    pub decisions: BTreeMap<DecisionId, Decision>,
    pub pulls: BTreeMap<PullId, Pull>,
    pub tickets: BTreeMap<TicketId, Ticket>,
    pub works: BTreeMap<WorkId, Work>,
    pub todos: BTreeMap<TodoId, Todo>,
    pub faults: BTreeMap<FaultId, Fault>,
    pub settings: Settings,
    pub settings_file: SettingsFile,
    pub limits: Option<Limits>,
    pub claude: ClaudeHealth,
    pub forge: ServiceRead,
    /// Empty until the engine looked.
    pub setup: Vec<SetupItem>,
    pub update: AppUpdate,
    /// What the tracker says about each followed team. A team that is not here was not read yet.
    pub teams: Vec<TeamRead>,
    /// The last answer of the tracker. None until the engine asked with the token of now.
    pub tracker_read: Option<TrackerRead>,
    pub status: HashMap<RepoId, RepoStatus>,
    /// Only the threads that a window asked for.
    pub open: HashMap<ThreadId, OpenThread>,
    /// Messages of the reviews. A thread and the Reviews page read the same list.
    pub messages: BTreeMap<MessageId, ReviewMessage>,
}

#[derive(Debug, Default)]
pub struct OpenThread {
    pub turns: BTreeMap<u32, Turn>,
    pub steps: HashMap<TurnId, BTreeMap<u32, Step>>,
    pub checkpoints: BTreeMap<CheckpointId, Checkpoint>,
    pub deliveries: BTreeMap<DeliveryId, Delivery>,
    pub posts: BTreeMap<PostId, Post>,
    pub live: String,
    /// The engine has older turns.
    pub more: bool,
}

impl OpenThread {
    pub fn steps_of(&self, turn: &TurnId) -> impl Iterator<Item = &Step> {
        self.steps.get(turn).into_iter().flat_map(|steps| steps.values())
    }

    pub fn last_turn(&self) -> Option<&Turn> {
        self.turns.values().next_back()
    }

    /// The last finished turn of Claude that changed files, if it has a checkpoint. The thread shows its files and the
    /// panel its diff.
    pub fn changes_turn(&self) -> Option<&Turn> {
        let mut ended = self.turns.values().rev().filter(|turn| turn.origin.calls_claude() && !turn.state.is_open());
        ended.find(|turn| !turn.changed.is_empty()).filter(|turn| turn.checkpoint.is_some())
    }
}

/// What a change touches, so that a window draws again only that part.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Touch {
    /// The sidebar, the top bar or the settings.
    Shell,
    Thread(ThreadId),
    Pull(PullId),
    Ticket(TicketId),
    Work(WorkId),
    Todo,
}

/// One group of the Reviews page, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PullGroup {
    /// Comments of Claude or answers wait for the user, or the review leaves.
    ToRead,
    ToReview,
    Yours,
    /// The author has the comments of the user.
    Waiting,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThreadGroup {
    Yours,
    Working,
    Recent,
}

impl Replica {
    pub fn load(&mut self, snapshot: Snapshot) {
        fn by_id<K: Ord, V>(items: Vec<V>, key: impl Fn(&V) -> K) -> BTreeMap<K, V> {
            items.into_iter().map(|item| (key(&item), item)).collect()
        }
        self.seq = snapshot.seq;
        self.workspaces = by_id(snapshot.workspaces, |w| w.id.clone());
        self.repos = by_id(snapshot.repos, |r| r.id.clone());
        self.threads = by_id(snapshot.threads, |t| t.id.clone());
        self.decisions = by_id(snapshot.decisions, |d| d.id.clone());
        self.pulls = by_id(snapshot.pulls, |p| p.id.clone());
        self.tickets = by_id(snapshot.tickets, |t| t.id.clone());
        self.works = by_id(snapshot.works, |work| work.id.clone());
        self.todos = by_id(snapshot.todos, |todo| todo.id.clone());
        self.faults = by_id(snapshot.faults, |f| f.id.clone());
        self.settings = snapshot.settings;
        self.limits = snapshot.limits;
        self.claude = snapshot.claude;
        self.settings_file = snapshot.settings_file;
        self.open.clear();
        self.messages.clear();
    }

    /// Adds a page of turns. A second page goes before the first one.
    pub fn load_thread(&mut self, page: ThreadPage) -> ThreadId {
        let id = page.thread.id.clone();
        let open = self.open.entry(id.clone()).or_default();
        for turn in page.turns {
            open.turns.insert(turn.index, turn);
        }
        for step in page.steps {
            open.steps.entry(step.turn.clone()).or_default().insert(step.index, step);
        }
        open.checkpoints.extend(page.checkpoints.into_iter().map(|c| (c.id.clone(), c)));
        open.deliveries.extend(page.deliveries.into_iter().map(|d| (d.id.clone(), d)));
        open.posts.extend(page.posts.into_iter().map(|p| (p.id.clone(), p)));
        open.live = page.live;
        open.more = page.more;
        self.messages.extend(page.messages.into_iter().map(|m| (m.id.clone(), m)));
        self.decisions.extend(page.decisions.into_iter().map(|d| (d.id.clone(), d)));
        self.threads.insert(id.clone(), page.thread);
        id
    }

    pub fn load_review(&mut self, page: ReviewPage) {
        self.messages.extend(page.messages.into_iter().map(|m| (m.id.clone(), m)));
    }

    pub fn apply(&mut self, change: Change) -> Touch {
        match change {
            Change::Workspace(w) => {
                self.workspaces.insert(w.id.clone(), w);
            }
            Change::WorkspaceGone(id) => {
                self.workspaces.remove(&id);
            }
            Change::Repo(r) => {
                self.repos.insert(r.id.clone(), r);
            }
            Change::RepoGone(id) => {
                self.repos.remove(&id);
            }
            Change::Settings(s) => self.settings = *s,
            Change::Thread(t) => {
                self.threads.insert(t.id.clone(), t);
            }
            Change::ThreadGone(id) => {
                self.threads.remove(&id);
                self.open.remove(&id);
                self.decisions.retain(|_, d| d.thread.as_ref() != Some(&id));
            }
            Change::Decision(d) => {
                self.decisions.insert(d.id.clone(), d);
            }
            Change::Pull(p) => {
                let id = p.id.clone();
                self.pulls.insert(id.clone(), *p);
                return Touch::Pull(id);
            }
            Change::PullGone(id) => {
                self.pulls.remove(&id);
                return Touch::Pull(id);
            }
            Change::Ticket(t) => {
                let id = t.id.clone();
                self.tickets.insert(id.clone(), *t);
                return Touch::Ticket(id);
            }
            Change::TicketGone(id) => {
                self.tickets.remove(&id);
                return Touch::Ticket(id);
            }
            Change::Work(work) => {
                let id = work.id.clone();
                self.works.insert(id.clone(), *work);
                return Touch::Work(id);
            }
            Change::WorkGone(id) => {
                self.works.remove(&id);
                return Touch::Work(id);
            }
            Change::Todo(todo) => return self.put_todo(&todo.id.clone(), Some(todo)),
            Change::TodoGone(id) => return self.put_todo(&id, None),
            Change::Message(m) => {
                let pull = m.pull.clone();
                self.messages.insert(m.id.clone(), m);
                return Touch::Pull(pull);
            }
            Change::MessageGone(pull, id) => {
                self.messages.remove(&id);
                return Touch::Pull(pull);
            }
            Change::Fault(f) => {
                self.faults.insert(f.id.clone(), f);
            }
            Change::FaultGone(id) => {
                self.faults.remove(&id);
            }
            Change::Turn(t) => {
                let thread = t.thread.clone();
                if let Some(open) = self.open.get_mut(&thread) {
                    // The turn can move, and the engine can give another place to a message that the window shows first.
                    open.turns.retain(|index, known| known.id != t.id || *index == t.index);
                    open.turns.insert(t.index, t);
                }
                return Touch::Thread(thread);
            }
            Change::TurnGone(thread, turn) => {
                if let Some(open) = self.open.get_mut(&thread) {
                    open.turns.retain(|_, t| t.id != turn);
                }
                return Touch::Thread(thread);
            }
            Change::Step(s) => {
                let thread = s.thread.clone();
                if let Some(open) = self.open.get_mut(&thread) {
                    open.steps.entry(s.turn.clone()).or_default().insert(s.index, s);
                }
                return Touch::Thread(thread);
            }
            Change::Checkpoint(c) => {
                let thread = c.thread.clone();
                if let Some(open) = self.open.get_mut(&thread) {
                    open.checkpoints.insert(c.id.clone(), c);
                }
                return Touch::Thread(thread);
            }
            Change::CheckpointGone(id) => {
                for open in self.open.values_mut() {
                    open.checkpoints.remove(&id);
                }
            }
            Change::Delivery(d) => {
                let thread = d.thread.clone();
                if let Some(open) = self.open.get_mut(&thread) {
                    open.deliveries.insert(d.id.clone(), d);
                }
                return Touch::Thread(thread);
            }
            Change::Post(p) => {
                let thread = p.thread.clone();
                if let Some(open) = self.open.get_mut(&thread) {
                    open.posts.insert(p.id.clone(), p);
                }
                return Touch::Thread(thread);
            }
        }
        Touch::Shell
    }

    fn put_todo(&mut self, id: &TodoId, todo: Option<Todo>) -> Touch {
        match todo {
            Some(todo) => self.todos.insert(id.clone(), todo),
            None => self.todos.remove(id),
        };
        Touch::Todo
    }

    /// Applies the live events that change the state. The window handles the others itself.
    pub fn apply_live(&mut self, live: &Live) -> Option<Touch> {
        match live {
            Live::Text { thread, text, .. } => {
                self.open.get_mut(thread)?.live.push_str(text);
                Some(Touch::Thread(thread.clone()))
            }
            Live::TextDone { thread, .. } => {
                self.open.get_mut(thread)?.live.clear();
                Some(Touch::Thread(thread.clone()))
            }
            Live::Limits(limits) => {
                let heavy = self.limits.take().map(|old| old.heavy).unwrap_or_default();
                let mut limits = limits.clone();
                if limits.heavy.is_empty() {
                    limits.heavy = heavy;
                }
                self.limits = Some(limits);
                Some(Touch::Shell)
            }
            Live::RepoStatus { repo, status } => {
                self.status.insert(repo.clone(), status.clone());
                Some(Touch::Shell)
            }
            Live::SettingsFile(file) => {
                self.settings_file = file.clone();
                Some(Touch::Shell)
            }
            Live::Claude(health) => {
                self.claude = health.clone();
                Some(Touch::Shell)
            }
            Live::Forge(read) => {
                self.forge = read.clone();
                Some(Touch::Shell)
            }
            Live::Setup(items) => {
                self.setup = items.clone();
                Some(Touch::Shell)
            }
            Live::Update(update) => {
                self.update = update.clone();
                Some(Touch::Shell)
            }
            Live::Teams(teams) => {
                self.teams.clone_from(teams);
                Some(Touch::Shell)
            }
            Live::TrackerRead(read) => {
                self.tracker_read = Some(read.clone());
                Some(Touch::Shell)
            }
            _ => None,
        }
    }

    /// The threads of the sidebar, from the most recent.
    pub fn threads_in(&self, workspace: &WorkspaceId, group: ThreadGroup) -> Vec<&Thread> {
        let mut threads: Vec<_> = self
            .threads
            .values()
            .filter(|t| &t.workspace == workspace && !t.archived)
            .filter(|t| t.has_own_row())
            .filter(|t| self.group_of(t) == group)
            .collect();
        threads.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
        threads
    }

    /// The threads that a stop of the engine cut since this time.
    pub fn cut_since(&self, at: Timestamp) -> usize {
        let is_cut = |thread: &&Thread| {
            matches!(thread.status, ThreadStatus::Interrupted { at: cut } if cut >= at) && !thread.archived
        };
        self.threads.values().filter(is_cut).count()
    }

    pub fn group_of(&self, thread: &Thread) -> ThreadGroup {
        match thread.status {
            _ if self.waits_for_user(thread) => ThreadGroup::Yours,
            ThreadStatus::Working => ThreadGroup::Working,
            _ if thread.launched > 0 || thread.goes_on().is_some() => ThreadGroup::Working,
            _ if matches!(thread.activity, Activity::ReadyToShip { .. }) => ThreadGroup::Yours,
            _ if self.failing_delivery(thread).is_some() => ThreadGroup::Yours,
            _ => ThreadGroup::Recent,
        }
    }

    /// Claude, or what it launched, works now in a thread of this workspace.
    pub fn works_in(&self, workspace: &WorkspaceId) -> bool {
        let works = |thread: &Thread| thread.status == ThreadStatus::Working || thread.launched > 0;
        self.threads.values().any(|thread| thread.workspace == *workspace && works(thread))
    }

    /// A stop of the engine would interrupt Claude: it works in a thread, or waits there in the middle of its turn.
    pub fn is_working(&self) -> bool {
        let in_turn = |thread: &Thread| matches!(thread.status, ThreadStatus::Working | ThreadStatus::Waiting);
        self.threads.values().any(|thread| thread.launched > 0 || in_turn(thread))
    }

    /// Claude cannot go on in this thread without the user.
    pub fn waits_for_user(&self, thread: &Thread) -> bool {
        let is_stopped = matches!(
            thread.status,
            ThreadStatus::Waiting | ThreadStatus::Interrupted { .. } | ThreadStatus::Failed { .. }
        );
        is_stopped && thread.goes_on().is_none() || self.next_decision(&thread.id).is_some() || !thread.asks.is_empty()
    }

    /// The pull request that the thread delivered, while it is open and its checks fail.
    pub fn failing_delivery(&self, thread: &Thread) -> Option<&Pull> {
        let pull = self.pulls.get(thread.delivered.as_ref()?)?;
        let fails = pull.checks.as_ref().is_some_and(|checks| checks.state == Some(CheckState::Failure));
        (pull.state == PullState::Open && fails).then_some(pull)
    }

    pub fn last_workspace(&self) -> Option<&Workspace> {
        last_workspace(self.workspaces.values())
    }

    pub fn latest_thread(&self, workspace: &WorkspaceId) -> Option<&Thread> {
        latest_thread(self.threads.values(), workspace)
    }

    /// The repositories of a new thread: those of the last thread that the user started, or all those of the workspace.
    pub fn last_place(&self, workspace: &WorkspaceId) -> Vec<RepoId> {
        let all = self.workspaces.get(workspace).map(|workspace| workspace.repos.as_slice()).unwrap_or_default();
        let threads = self.threads.values().filter(|thread| &thread.workspace == workspace && thread.has_own_row());
        match threads.max_by_key(|thread| thread.created_at) {
            Some(last) => all.iter().filter(|repo| last.repos().any(|here| here == *repo)).cloned().collect(),
            None => all.to_vec(),
        }
    }

    /// The oldest question of a thread. The banner shows one at a time.
    pub fn next_decision(&self, thread: &ThreadId) -> Option<&Decision> {
        self.decisions
            .values()
            .filter(|d| d.is_open() && d.thread.as_ref() == Some(thread))
            .min_by_key(|d| d.created_at)
    }

    /// Claude stopped in the middle of its turn for an answer. A proposed rule does not stop it.
    pub fn holds_for_answer(&self, thread: &ThreadId) -> bool {
        self.decisions.values().any(|decision| {
            decision.is_open()
                && decision.thread.as_ref() == Some(thread)
                && matches!(decision.kind, DecisionKind::Question { .. } | DecisionKind::Permission { .. })
        })
    }

    pub fn pulls_in(&self, group: PullGroup) -> Vec<&Pull> {
        let mut pulls: Vec<_> = self.pulls.values().filter(|p| group_of_pull(p) == group).collect();
        pulls.sort_by_key(|p| std::cmp::Reverse(p.listed_at()));
        pulls
    }

    /// The errors to show first: a correction waits, then the crashes, then the most frequent.
    pub fn faults_by_weight(&self) -> Vec<&Fault> {
        let mut faults: Vec<_> = self.faults.values().collect();
        faults.sort_by_key(|f| {
            let rank = match f.state {
                FaultState::Studied if f.cure.is_some() => 0,
                FaultState::Fixed | FaultState::Ignored => 2,
                _ => 1,
            };
            (rank, !f.last.crash, std::cmp::Reverse(f.last.at))
        });
        faults
    }

    /// The number beside the maintainer entry.
    pub fn cures_waiting(&self) -> usize {
        self.faults.values().filter(|f| f.state == FaultState::Studied && f.cure.is_some()).count()
    }

    pub fn messages_of(&self, pull: &PullId) -> Vec<&ReviewMessage> {
        let mut messages: Vec<_> = self.messages.values().filter(|m| &m.pull == pull).collect();
        messages.sort_by(|a, b| (&a.anchor.path, a.anchor.line, a.at).cmp(&(&b.anchor.path, b.anchor.line, b.at)));
        messages
    }
}

pub fn group_of_pull(pull: &Pull) -> PullGroup {
    let is_open = pull.state == PullState::Open;
    match pull.review.stage {
        _ if pull.review.send != SendState::Idle => PullGroup::ToRead,
        ReviewStage::Running => PullGroup::ToReview,
        _ if !is_open => PullGroup::Done,
        ReviewStage::Ready => PullGroup::ToRead,
        _ if pull.mine => PullGroup::Yours,
        ReviewStage::New => PullGroup::ToReview,
        ReviewStage::Sent if pull.remarks > 0 => PullGroup::ToRead,
        ReviewStage::Sent if pull.review.verdict == Verdict::Approve => PullGroup::Done,
        ReviewStage::Sent => PullGroup::Waiting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::*;

    #[test]
    fn a_thread_whose_pull_request_fails_its_checks_goes_to_the_user() {
        let mut replica = Replica::default();
        let thread = Thread { delivered: Some("p".into()), ..thread("a") };
        let failed = Checks { state: Some(CheckState::Failure), all: Vec::new() };
        replica.apply(Change::Thread(thread.clone()));
        replica.apply(Change::Pull(Box::new(Pull { checks: Some(failed.clone()), ..pull("p") })));
        assert_eq!(replica.group_of(&thread), ThreadGroup::Yours);
        let passed = Checks { state: Some(CheckState::Success), ..failed.clone() };
        replica.apply(Change::Pull(Box::new(Pull { checks: Some(passed), ..pull("p") })));
        assert_eq!(replica.group_of(&thread), ThreadGroup::Recent);
        let merged = Pull { checks: Some(failed), state: PullState::Merged, ..pull("p") };
        replica.apply(Change::Pull(Box::new(merged)));
        assert_eq!(replica.group_of(&thread), ThreadGroup::Recent, "a merged pull request needs nothing");
    }

    #[test]
    fn a_stop_of_the_engine_counts_its_own_threads_only() {
        let mut replica = Replica::default();
        let stop = Timestamp::from_secs(1_000);
        let cut = |id: &str, secs| Thread {
            status: ThreadStatus::Interrupted { at: Timestamp::from_secs(secs) },
            ..thread(id)
        };
        let threads =
            [cut("now", 1_000), cut("before", 999), Thread { archived: true, ..cut("away", 1_001) }, thread("idle")];
        for thread in threads {
            replica.apply(Change::Thread(thread));
        }
        assert_eq!(replica.cut_since(stop), 1);
    }

    #[test]
    fn only_an_answer_that_claude_needs_holds_its_turn() {
        let mut replica = Replica::default();
        let (thread, other) = (thread("a"), thread("b"));
        let asked = decision("d", &thread);
        replica.apply(Change::Decision(asked.clone()));
        assert!(replica.holds_for_answer(&thread.id) && !replica.holds_for_answer(&other.id));
        let arrived = DecisionKind::PullArrived { pull: "p".into() };
        replica.apply(Change::Decision(Decision { kind: arrived, ..asked.clone() }));
        assert!(!replica.holds_for_answer(&thread.id));
        replica.apply(Change::Decision(Decision { expired: true, ..asked }));
        assert!(!replica.holds_for_answer(&thread.id));
    }

    #[test]
    fn claude_works_until_no_turn_and_no_command_runs() {
        let mut replica = Replica::default();
        let thread = thread("a");
        let mut works = |status: ThreadStatus, launched: u32| {
            replica.apply(Change::Thread(Thread { status, launched, ..thread.clone() }));
            replica.is_working()
        };
        assert!(works(ThreadStatus::Working, 0) && works(ThreadStatus::Waiting, 0) && works(ThreadStatus::Idle, 1));
        assert!(!works(ThreadStatus::Idle, 0) && !works(ThreadStatus::Failed { reason: "x".into() }, 0));
    }

    #[test]
    fn a_thread_with_an_open_decision_goes_to_the_user() {
        let mut replica = Replica::default();
        let thread = thread("a");
        let workspace = thread.workspace.clone();
        replica.apply(Change::Thread(Thread { status: ThreadStatus::Working, ..thread.clone() }));
        assert_eq!(replica.threads_in(&workspace, ThreadGroup::Working).len(), 1);
        assert!(replica.works_in(&workspace) && !replica.works_in(&"other".into()));

        let mut decision = decision("d", &thread);
        replica.apply(Change::Decision(decision.clone()));
        assert_eq!(replica.threads_in(&workspace, ThreadGroup::Yours).len(), 1);
        assert_eq!(replica.threads_in(&workspace, ThreadGroup::Working).len(), 0);

        decision.answer = Some(Answer::Allow { always: false });
        replica.apply(Change::Decision(decision));
        assert_eq!(replica.threads_in(&workspace, ThreadGroup::Working).len(), 1);
    }

    #[test]
    fn a_new_thread_goes_where_the_last_one_went() {
        let mut replica = Replica::default();
        let of = |repo: &str| vec![Subject::Repo { repo: repo.into() }];
        let first = Thread { subjects: of("one"), created_at: Timestamp(1), ..thread("a") };
        let workspace = Workspace {
            id: first.workspace.clone(),
            name: "A workspace".into(),
            repos: vec!["one".into(), "two".into()],
            opened_at: Timestamp(0),
            look: Default::default(),
        };
        replica.apply(Change::Workspace(workspace.clone()));
        assert_eq!(replica.last_place(&workspace.id), workspace.repos, "without a thread, all the repositories");
        replica.apply(Change::Thread(first));
        assert_eq!(replica.last_place(&workspace.id), ["one".into()]);
        let review = ThreadKind::Review { pull: "p".into() };
        replica.apply(Change::Thread(Thread {
            subjects: of("two"),
            created_at: Timestamp(3),
            kind: review,
            ..thread("b")
        }));
        assert_eq!(replica.last_place(&workspace.id), ["one".into()], "a review is not a choice of the user");
        replica.apply(Change::Thread(Thread { subjects: Vec::new(), created_at: Timestamp(4), ..thread("c") }));
        assert!(replica.last_place(&workspace.id).is_empty(), "the last thread has no repository");
    }

    #[test]
    fn a_thread_works_while_its_subagents_work_after_the_turn() {
        let mut replica = Replica::default();
        let thread = Thread { launched: 5, ..thread("a") };
        replica.apply(Change::Thread(thread.clone()));
        assert_eq!(replica.group_of(&thread), ThreadGroup::Working);
        let done = Thread { launched: 0, ..thread };
        replica.apply(Change::Thread(done.clone()));
        assert_eq!(replica.group_of(&done), ThreadGroup::Recent);
    }

    #[test]
    fn a_thread_that_goes_on_alone_after_a_limit_does_not_wait_for_the_user() {
        let status = ThreadStatus::Failed { reason: LIMIT_REACHED.into() };
        let stopped = Thread { status, ..thread("a") };
        let goes_on = Thread { goes_on_at: Some(Timestamp(9)), ..stopped.clone() };
        let replica = Replica::default();
        assert_eq!(replica.group_of(&goes_on), ThreadGroup::Working);
        assert_eq!(replica.group_of(&stopped), ThreadGroup::Yours, "nothing starts it again");
        let idle = Thread { status: ThreadStatus::Idle, ..goes_on };
        assert_eq!((replica.group_of(&idle), idle.goes_on()), (ThreadGroup::Recent, None), "the user stopped the wait");
    }

    #[test]
    fn a_review_thread_stays_out_of_the_sidebar() {
        let mut replica = Replica::default();
        let thread = Thread { kind: ThreadKind::Review { pull: "p".into() }, ..thread("a") };
        let workspace = thread.workspace.clone();
        replica.apply(Change::Thread(thread));
        assert!(replica.threads_in(&workspace, ThreadGroup::Recent).is_empty());
    }

    #[test]
    fn a_pull_request_goes_from_group_to_group_until_it_ends() {
        let mut pull = Pull { remarks: 0, mine: false, ..pull("p") };
        let mut group = |change: &dyn Fn(&mut Pull)| {
            change(&mut pull);
            group_of_pull(&pull)
        };
        assert_eq!(group(&|_| {}), PullGroup::ToReview);
        assert_eq!(group(&|pull| pull.review.stage = ReviewStage::Running), PullGroup::ToReview);
        assert_eq!(group(&|pull| pull.review.stage = ReviewStage::Ready), PullGroup::ToRead);
        assert_eq!(group(&|pull| pull.review.stage = ReviewStage::Sent), PullGroup::Waiting);
        assert_eq!(group(&|pull| pull.remarks = 1), PullGroup::ToRead, "an answer comes back to the user");
        assert_eq!(group(&|pull| (pull.remarks, pull.review.verdict) = (0, Verdict::Approve)), PullGroup::Done);
        assert_eq!(group(&|pull| pull.review = Review::default()), PullGroup::ToReview);
        assert_eq!(group(&|pull| pull.mine = true), PullGroup::Yours);
        assert_eq!(group(&|pull| pull.state = PullState::Merged), PullGroup::Done);
    }

    #[test]
    fn live_text_grows_then_goes_when_the_step_arrives() {
        let mut replica = Replica::default();
        let thread = thread("a");
        replica.load_thread(page(thread.clone()));
        for text in ["Bon", "jour"] {
            replica.apply_live(&Live::Text { thread: thread.id.clone(), turn: "t".into(), text: text.into() });
        }
        assert_eq!(replica.open[&thread.id].live, "Bonjour");
        replica.apply_live(&Live::TextDone { thread: thread.id.clone(), turn: "t".into() });
        assert_eq!(replica.open[&thread.id].live, "");
    }

    #[test]
    fn a_turn_that_moves_leaves_its_old_place() {
        let mut replica = Replica::default();
        let thread = thread("a");
        replica.load_thread(ThreadPage { turns: vec![turn("one", &thread, 0)], ..page(thread.clone()) });
        for (id, index) in [("two", 1), ("three", 2), ("two", 5), ("two", 5)] {
            replica.apply(Change::Turn(turn(id, &thread, index)));
        }
        let turns = &replica.open[&thread.id].turns;
        let order: Vec<_> = turns.iter().map(|(index, turn)| (*index, turn.id.as_str())).collect();
        assert_eq!(order, [(0, "one"), (2, "three"), (5, "two")]);
    }

    #[test]
    fn a_second_page_keeps_the_order_of_the_turns() {
        let mut replica = Replica::default();
        let thread = thread("a");
        let with = |indexes: std::ops::Range<u32>| ThreadPage {
            turns: indexes.map(|i| turn(&format!("t{i}"), &thread, i)).collect(),
            ..page(thread.clone())
        };
        replica.load_thread(with(5..8));
        replica.load_thread(with(2..5));
        let order: Vec<_> = replica.open[&thread.id].turns.keys().copied().collect();
        assert_eq!(order, [2, 3, 4, 5, 6, 7]);
    }
}
