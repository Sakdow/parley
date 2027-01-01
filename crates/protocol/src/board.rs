//! Who acts next on each work of a workspace: the rows of the page Work, from the tickets, the reviews and the threads.

use crate::{
    replica::{Replica, ThreadGroup},
    *,
};
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::BTreeSet};

/// The threads that wait for nobody, after the first ones of the page. The search finds the others.
const RECENT: usize = 10;
const DONE: usize = 20;

/// Who acts next. The page shows the groups in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stand {
    Yours,
    Working,
    Paused,
    Others,
    ToStart,
    Later,
    Recent,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RowKind {
    Ticket,
    Review,
    Thread,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowOf {
    Ticket(TicketId),
    Review(PullId),
    Thread(ThreadId),
}

impl RowOf {
    pub fn kind(&self) -> RowKind {
        match self {
            Self::Ticket(_) => RowKind::Ticket,
            Self::Review(_) => RowKind::Review,
            Self::Thread(_) => RowKind::Thread,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardRow {
    pub of: RowOf,
    pub stand: Stand,
    /// When it moved last, or since when Claude works on it.
    pub at: Timestamp,
}

/// The works, the reviews and the questions that wait for the user, and the agents that work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub work: usize,
    pub reviews: usize,
    pub questions: usize,
    pub agents: usize,
}

fn moved(thread: &Thread, stand: Stand) -> Timestamp {
    thread.busy_since.filter(|_| stand == Stand::Working).unwrap_or(thread.updated_at)
}

/// Who acts next on a pull request. `None` when nobody does, or when nothing says that the user takes part.
pub fn stand_of_pull(pull: &Pull) -> Option<Stand> {
    if pull.review.stage == ReviewStage::Running {
        return Some(Stand::Working);
    }
    if pull.state != PullState::Open {
        return None;
    }
    let fails = pull.checks.as_ref().is_some_and(|checks| checks.state == Some(CheckState::Failure));
    let is_stopped = pull.remarks > 0 || pull.conflict || fails;
    match pull.review.stage {
        ReviewStage::Ready => Some(Stand::Yours),
        _ if pull.mine && (is_stopped || pull.waits_merge()) => Some(Stand::Yours),
        _ if pull.mine && pull.is_mergeable() => Some(Stand::Later),
        ReviewStage::Sent if pull.remarks > 0 => Some(Stand::Yours),
        ReviewStage::Sent if pull.review.verdict != Verdict::Approve => Some(Stand::Others),
        ReviewStage::Sent => None,
        _ if pull.mine => None,
        _ => (pull.requested && !pull.draft).then_some(Stand::Yours),
    }
}

impl Replica {
    /// `None` for a ticket that the user neither has nor keeps. The work of Claude on it says more: see
    /// `stand_of_ticket`.
    fn stand_without_work(&self, ticket: &Ticket) -> Option<Stand> {
        match ticket.later {
            _ if self.is_over(ticket) => None,
            true => Some(Stand::Later),
            false => ticket.mine.then_some(Stand::ToStart),
        }
    }

    /// The last work of Claude on a ticket.
    pub fn work_on(&self, ticket: &TicketId) -> Option<&Work> {
        self.works.values().filter(|work| &work.ticket == ticket).max_by_key(|work| work.started_at)
    }

    /// A work that the user left, or that made no pull request, does not finish the ticket.
    pub fn stand_of_ticket(&self, ticket: &Ticket) -> Option<Stand> {
        let Some(work) = self.work_on(&ticket.id) else { return self.stand_without_work(ticket) };
        let stand = self.stand_of_work(work);
        let is_left = stand == Stand::Done && (work.is_left() || self.pulls_of_work(work).next().is_none());
        Some(if is_left { self.stand_without_work(ticket).unwrap_or(stand) } else { stand })
    }

    fn pulls_of_work<'a>(&'a self, work: &'a Work) -> impl Iterator<Item = &'a PullId> {
        self.threads.get(&work.thread).into_iter().flat_map(|thread| work.pulls(thread))
    }

    /// Who acts next on the pull requests that left. `None` when none of them is open.
    fn stand_of_sent<'a>(&self, pulls: impl Iterator<Item = &'a PullId>) -> Option<Stand> {
        let open = pulls.filter_map(|pull| self.pulls.get(pull)).filter(|pull| pull.state == PullState::Open);
        let stands = open.map(|pull| match stand_of_pull(pull) {
            Some(stand @ (Stand::Yours | Stand::Later)) => stand,
            _ => Stand::Others,
        });
        let all: BTreeSet<Stand> = stands.collect();
        [Stand::Yours, Stand::Others, Stand::Later].into_iter().find(|stand| all.contains(stand))
    }

    pub fn stand_of_work(&self, work: &Work) -> Stand {
        let thread = self.threads.get(&work.thread);
        if work.is_done() {
            return self.stand_of_sent(self.pulls_of_work(work)).unwrap_or(Stand::Done);
        }
        if thread.is_some_and(|thread| thread.goes_on().is_some() && !self.waits_for_user(thread)) {
            return Stand::Working;
        }
        let asks = |step: &WorkStep| matches!(step.state, StepState::Asks | StepState::Stopped);
        if work.steps.iter().any(asks) || thread.is_some_and(|thread| self.waits_for_user(thread)) {
            return Stand::Yours;
        }
        if work.paused && work.running().is_none() { Stand::Paused } else { Stand::Working }
    }

    pub fn stand_of_thread(&self, thread: &Thread) -> Stand {
        let delivered = thread.delivered.as_ref();
        let is_merged = |pull: &PullId| self.pulls.get(pull).is_some_and(|pull| pull.state == PullState::Merged);
        match self.group_of(thread) {
            ThreadGroup::Yours => Stand::Yours,
            ThreadGroup::Working => Stand::Working,
            ThreadGroup::Recent => match self.stand_of_sent(delivered.into_iter()) {
                Some(stand) => stand,
                None if delivered.is_some_and(is_merged) => Stand::Done,
                None => Stand::Recent,
            },
        }
    }

    /// The rows of the page Work, from the group that acts first, and from the last change in each group.
    pub fn board(&self, workspace: &WorkspaceId) -> Vec<BoardRow> {
        let threads = self
            .threads
            .values()
            .filter(|thread| thread.has_own_row() && !thread.archived && &thread.workspace == workspace);
        let mut rows: Vec<_> = threads
            .map(|thread| {
                let stand = self.stand_of_thread(thread);
                BoardRow { of: RowOf::Thread(thread.id.clone()), stand, at: moved(thread, stand) }
            })
            .collect();
        if self.settings.review.on_work {
            rows.extend(self.reviews_of_board(workspace, &rows));
        }
        rows.extend(self.tickets.values().filter_map(|ticket| {
            let work = self.work_on(&ticket.id);
            if work.is_some_and(|work| &work.workspace != workspace) {
                return None;
            }
            let thread = work.and_then(|work| self.threads.get(&work.thread));
            let stand = self.stand_of_ticket(ticket)?;
            let at = thread.map_or(ticket.updated_at, |thread| moved(thread, stand));
            Some(BoardRow { of: RowOf::Ticket(ticket.id.clone()), stand, at })
        }));
        rows.sort_by_key(|row| (row.stand, Reverse(row.at)));
        let mut left = [(Stand::Recent, RECENT), (Stand::Done, DONE)];
        rows.retain(|row| match left.iter_mut().find(|(stand, _)| *stand == row.stand) {
            Some((_, 0)) => false,
            Some((_, left)) => {
                *left -= 1;
                true
            }
            None => true,
        });
        rows
    }

    /// A pass that asks a question waits for the user.
    fn stand_of_review_row(&self, pull: &Pull) -> Option<Stand> {
        let thread = pull.review.thread.as_ref().and_then(|thread| self.threads.get(thread));
        match stand_of_pull(pull)? {
            Stand::Working if thread.is_some_and(|thread| self.waits_for_user(thread)) => Some(Stand::Yours),
            stand => Some(stand),
        }
    }

    /// The thread that made a pull request already says what waits on it, so this one stays out.
    fn reviews_of_board(&self, workspace: &WorkspaceId, threads: &[BoardRow]) -> Vec<BoardRow> {
        let told: BTreeSet<_> = threads
            .iter()
            .filter(|row| row.stand < Stand::Recent)
            .filter_map(|row| match &row.of {
                RowOf::Thread(thread) => self.threads.get(thread)?.delivered.as_ref(),
                _ => None,
            })
            .chain(self.works.values().flat_map(|work| self.pulls_of_work(work)))
            .collect();
        let repos = self.workspaces.get(workspace).map(|workspace| workspace.repos.as_slice()).unwrap_or_default();
        let is_here = |pull: &&Pull| pull.repo.as_ref().is_none_or(|repo| repos.contains(repo));
        self.pulls
            .values()
            .filter(|pull| !told.contains(&pull.id))
            .filter(is_here)
            .filter_map(|pull| {
                let stand = self.stand_of_review_row(pull)?;
                Some(BoardRow { of: RowOf::Review(pull.id.clone()), stand, at: pull.updated_at })
            })
            .collect()
    }

    /// What the user keeps in the sidebar, the most recent first. A thread shows only in its workspace.
    pub fn pinned(&self, workspace: &WorkspaceId) -> Vec<RowOf> {
        let threads = self.threads.values().filter(|thread| {
            thread.pinned && !thread.archived && thread.has_own_row() && &thread.workspace == workspace
        });
        let pulls = self.pulls.values().filter(|pull| pull.pinned);
        let tickets = self.tickets.values().filter(|ticket| ticket.pinned);
        let mut rows: Vec<_> = threads
            .map(|thread| (thread.updated_at, RowOf::Thread(thread.id.clone())))
            .chain(pulls.map(|pull| (pull.updated_at, RowOf::Review(pull.id.clone()))))
            .chain(tickets.map(|ticket| (ticket.updated_at, RowOf::Ticket(ticket.id.clone()))))
            .collect();
        rows.sort_by_key(|(at, _)| Reverse(*at));
        rows.into_iter().map(|(_, row)| row).collect()
    }

    pub fn is_pinned(&self, row: &RowOf) -> bool {
        match row {
            RowOf::Ticket(ticket) => self.tickets.get(ticket).is_some_and(|ticket| ticket.pinned),
            RowOf::Review(pull) => self.pulls.get(pull).is_some_and(|pull| pull.pinned),
            RowOf::Thread(thread) => self.threads.get(thread).is_some_and(|thread| thread.pinned),
        }
    }

    /// What the sidebar counts beside each page.
    pub fn counts(&self, workspace: &WorkspaceId) -> Counts {
        let is_question = |decision: &&Decision| {
            decision.is_open()
                && &decision.workspace == workspace
                && matches!(decision.kind, DecisionKind::Question { .. })
        };
        let threads = || self.threads.values().filter(|thread| &thread.workspace == workspace && !thread.archived);
        Counts {
            work: self.board(workspace).iter().filter(|row| row.stand == Stand::Yours).count(),
            reviews: self
                .pulls
                .values()
                .filter(|pull| match pull.review.stage {
                    // The user reads this review, or says that nothing has to leave.
                    ReviewStage::Ready => stand_of_pull(pull) == Some(Stand::Yours),
                    ReviewStage::Running => self.stand_of_review_row(pull) == Some(Stand::Yours),
                    _ => stand_of_pull(pull) == Some(Stand::Yours) && self.asks(pull),
                })
                .count(),
            questions: self.decisions.values().filter(is_question).count()
                + threads().map(|thread| thread.asks.len()).sum::<usize>(),
            agents: threads().map(Thread::agents_at_work).sum(),
        }
    }

    /// The number beside Tickets: those that the user has and did not start.
    pub fn tickets_to_start(&self) -> usize {
        self.tickets.values().filter(|ticket| self.stand_of_ticket(ticket) == Some(Stand::ToStart)).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;

    fn stands(replica: &Replica) -> Vec<(RowKind, Stand)> {
        let workspace = fixtures::thread("a").workspace;
        replica.board(&workspace).into_iter().map(|row| (row.of.kind(), row.stand)).collect()
    }

    fn with(changes: impl IntoIterator<Item = Change>) -> Replica {
        let mut replica = Replica::default();
        for change in changes {
            replica.apply(change);
        }
        replica
    }

    fn pull(change: impl FnOnce(&mut Pull)) -> Change {
        let mut pull = Pull { requested: false, repo: None, ..fixtures::pull("p") };
        change(&mut pull);
        Change::Pull(Box::new(pull))
    }

    #[test]
    fn a_review_goes_to_the_one_who_acts_next() {
        let stand = |change: &dyn Fn(&mut Pull)| {
            let Change::Pull(pull) = pull(change) else { return None };
            stand_of_pull(&pull)
        };
        assert_eq!(stand(&|_| {}), None, "nobody asked the user");
        assert_eq!(stand(&|p| p.requested = true), Some(Stand::Yours));
        assert_eq!(stand(&|p| (p.requested, p.draft) = (true, true)), None);
        assert_eq!(stand(&|p| p.review.stage = ReviewStage::Running), Some(Stand::Working));
        assert_eq!(stand(&|p| p.review.stage = ReviewStage::Ready), Some(Stand::Yours));
        assert_eq!(stand(&|p| p.review.stage = ReviewStage::Sent), Some(Stand::Others));
        assert_eq!(stand(&|p| (p.review.stage, p.remarks) = (ReviewStage::Sent, 1)), Some(Stand::Yours));
        assert_eq!(stand(&|p| p.mine = true), None);
        assert_eq!(stand(&|p| (p.mine, p.conflict) = (true, true)), Some(Stand::Yours));
        assert_eq!(stand(&|p| (p.review.stage, p.state) = (ReviewStage::Ready, PullState::Merged)), None);
    }

    #[test]
    fn the_count_of_the_sidebar_has_the_pull_request_that_the_user_can_merge() {
        let approved = |state| {
            pull(|one| {
                one.mine = true;
                one.reviewers = vec![Reviewer { login: "robin".into(), state, at: None, old: false }];
            })
        };
        let reviews = |change| with([change]).pulls.values().filter_map(stand_of_pull).collect::<Vec<_>>();
        assert_eq!(reviews(approved(ReviewerState::Approved)), [Stand::Yours]);
        assert_eq!(reviews(approved(ReviewerState::Asked)), []);
        let later = pull(|one| {
            one.mine = true;
            one.reviewers =
                vec![Reviewer { login: "robin".into(), state: ReviewerState::Approved, at: None, old: false }];
            one.review.merge_later.clone_from(&one.head.sha);
        });
        assert_eq!(reviews(later), [Stand::Later]);
    }

    #[test]
    fn the_board_starts_with_what_waits_for_the_user() {
        let idle = fixtures::thread("a");
        let busy = Thread { id: "b".into(), status: ThreadStatus::Working, ..idle.clone() };
        let ticket = Ticket { mine: true, ..fixtures::ticket("t") };
        let replica = with([
            Change::Thread(idle),
            Change::Thread(busy),
            Change::Ticket(Box::new(ticket)),
            pull(|pull| pull.requested = true),
        ]);
        let expected = [
            (RowKind::Review, Stand::Yours),
            (RowKind::Thread, Stand::Working),
            (RowKind::Ticket, Stand::ToStart),
            (RowKind::Thread, Stand::Recent),
        ];
        assert_eq!(stands(&replica), expected);
    }

    #[test]
    fn a_thread_where_claude_works_says_since_when() {
        let busy = Thread {
            status: ThreadStatus::Working,
            busy_since: Some(Timestamp(2)),
            updated_at: Timestamp(9),
            ..fixtures::thread("a")
        };
        let at = |thread: &Thread| with([Change::Thread(thread.clone())]).board(&thread.workspace)[0].at;
        assert_eq!(at(&busy), Timestamp(2), "each new step does not move the row");
        assert_eq!(at(&Thread { status: ThreadStatus::Waiting, ..busy }), Timestamp(9));
    }

    #[test]
    fn a_question_of_a_subagent_puts_its_thread_with_what_waits_for_the_user() {
        let agents = vec!["Fix the reader".to_owned()];
        let busy = Thread { status: ThreadStatus::Working, launched: 1, agents, ..fixtures::thread("a") };
        let of = |thread: &Thread| {
            let replica = with([Change::Thread(thread.clone())]);
            let counts = replica.counts(&thread.workspace);
            (stands(&replica), counts.work, counts.questions, counts.agents)
        };
        assert_eq!(of(&busy), (vec![(RowKind::Thread, Stand::Working)], 0, 0, 2));
        let question = Post {
            id: "post_1".into(),
            thread: busy.id.clone(),
            from: Member::Agent("call".into()),
            author: "Fix the reader".into(),
            to: Some(Member::You),
            kind: PostKind::Question,
            text: "Stream or map the file?".into(),
            answers: None,
            at: Timestamp(1),
            read_by: Vec::new(),
        };
        let asks = Thread { asks: vec![question], ..busy };
        assert_eq!(of(&asks), (vec![(RowKind::Thread, Stand::Yours)], 1, 1, 2), "Claude still works");
    }

    #[test]
    fn the_number_of_agents_leaves_out_the_commands() {
        let count = |status: ThreadStatus, launched: u32, agents: &[&str]| {
            let agents = agents.iter().map(ToString::to_string).collect();
            let thread = Thread { status, launched, agents, ..fixtures::thread("a") };
            with([Change::Thread(thread.clone())]).counts(&thread.workspace).agents
        };
        assert_eq!(count(ThreadStatus::Working, 2, &[]), 1, "Claude and two commands");
        assert_eq!(count(ThreadStatus::Working, 2, &["Read"]), 2, "Claude, an agent and a command");
        assert_eq!(count(ThreadStatus::Idle, 1, &[]), 1, "Claude waits for its command");
        assert_eq!(count(ThreadStatus::Waiting, 1, &["Read"]), 1, "Claude waits for the user");
        assert_eq!(count(ThreadStatus::Idle, 0, &[]), 0);
    }

    #[test]
    fn a_pull_request_of_a_thread_that_shows_has_no_row() {
        let thread = Thread { delivered: Some("p".into()), ..fixtures::thread("a") };
        let mine = |conflict| pull(move |pull| (pull.mine, pull.conflict) = (true, conflict));
        let of = |conflict| stands(&with([Change::Thread(thread.clone()), mine(conflict)]));
        assert_eq!(of(false), [(RowKind::Thread, Stand::Others)]);
        assert_eq!(of(true), [(RowKind::Thread, Stand::Yours)], "the user corrects the conflict");
        let archived = Thread { archived: true, ..thread };
        assert_eq!(stands(&with([Change::Thread(archived), mine(true)])), [(RowKind::Review, Stand::Yours)]);
    }

    #[test]
    fn a_ticket_that_the_user_keeps_for_later_leaves_the_ones_to_start() {
        let ticket = Ticket { mine: true, later: true, ..fixtures::ticket("t") };
        let replica = with([Change::Ticket(Box::new(ticket))]);
        assert_eq!(stands(&replica), [(RowKind::Ticket, Stand::Later)]);
        assert_eq!(replica.tickets_to_start(), 0);
    }

    #[test]
    fn a_ticket_with_a_work_follows_it_and_its_thread_has_no_row() {
        let thread = Thread { work: Some("w".into()), status: ThreadStatus::Working, ..fixtures::thread("a") };
        let ticket = Ticket { mine: true, ..fixtures::ticket("t") };
        let work = fixtures::work("w", &thread, &ticket);
        let step = |state| WorkStep { state, ..work.steps[0].clone() };
        let with_work = |thread: &Thread, work: Work| {
            let changes = [
                Change::Thread(thread.clone()),
                Change::Ticket(Box::new(ticket.clone())),
                Change::Work(Box::new(work)),
                pull(|pull| pull.mine = true),
            ];
            stands(&with(changes))
        };
        let running = Work { steps: vec![step(StepState::Running)], ..work.clone() };
        assert_eq!(with_work(&thread, running.clone()), [(RowKind::Ticket, Stand::Working)]);
        let idle = Thread { status: ThreadStatus::Idle, ..thread };
        let asks = Work { steps: vec![step(StepState::Asks)], ..work.clone() };
        assert_eq!(with_work(&idle, asks), [(RowKind::Ticket, Stand::Yours)]);
        let waiting = Thread { status: ThreadStatus::Waiting, ..idle.clone() };
        assert_eq!(with_work(&waiting, running), [(RowKind::Ticket, Stand::Yours)], "Claude asks a question");
        let paused = Work { paused: true, ..work.clone() };
        assert_eq!(with_work(&idle, paused), [(RowKind::Ticket, Stand::Paused)]);
        let ended = Work { ended_at: Some(Timestamp(5)), ..work };
        let expected = [(RowKind::Ticket, Stand::ToStart)];
        assert_eq!(with_work(&idle, ended.clone()), expected, "without a pull request, the ticket still waits");
        let delivered = Thread { delivered: Some("p".into()), ..idle };
        assert_eq!(with_work(&delivered, ended), [(RowKind::Ticket, Stand::Others)], "its pull request has no row");
    }

    #[test]
    fn a_work_in_two_repositories_waits_for_the_one_that_needs_the_user() {
        let thread = Thread { work: Some("w".into()), delivered: Some("a".into()), ..fixtures::thread("a") };
        let ticket = Ticket { mine: true, ..fixtures::ticket("t") };
        let work = Work { ended_at: Some(Timestamp(5)), ..fixtures::work("w", &thread, &ticket) };
        let result = StepResult { pulls: vec!["b".into()], ..StepResult::default() };
        let steps = vec![WorkStep { state: StepState::Done, result: Some(result), ..work.steps[0].clone() }];
        let work = Work { steps, ..work };
        let of = |first: PullState, second: PullState, conflict: bool| {
            let one = |id: &str, state, conflict| {
                pull(move |pull| (pull.id, pull.mine, pull.state, pull.conflict) = (id.into(), true, state, conflict))
            };
            let work = Change::Work(Box::new(work.clone()));
            let changes = [Change::Thread(thread.clone()), Change::Ticket(Box::new(ticket.clone())), work];
            stands(&with(changes.into_iter().chain([one("a", first, false), one("b", second, conflict)])))
        };
        use PullState::{Merged, Open};
        assert_eq!(of(Merged, Open, false), [(RowKind::Ticket, Stand::Others)], "one is not merged");
        assert_eq!(of(Open, Open, true), [(RowKind::Ticket, Stand::Yours)]);
        assert_eq!(of(Merged, Merged, false), [(RowKind::Ticket, Stand::Done)]);
    }

    #[test]
    fn a_pass_that_asks_a_question_waits_for_the_user() {
        let kind = || ThreadKind::Review { pull: "p".into() };
        let thread = |status| Thread { kind: kind(), status, ..fixtures::thread("a") };
        let running =
            || pull(|pull| (pull.review.stage, pull.review.thread) = (ReviewStage::Running, Some("a".into())));
        let of = |status| {
            let thread = thread(status);
            let replica = with([Change::Thread(thread.clone()), running()]);
            let review = replica.board(&thread.workspace).into_iter().find(|row| row.of.kind() == RowKind::Review);
            (review.map(|row| row.stand), replica.counts(&thread.workspace).reviews)
        };
        assert_eq!(of(ThreadStatus::Working), (Some(Stand::Working), 0));
        assert_eq!(of(ThreadStatus::Waiting), (Some(Stand::Yours), 1));
    }

    #[test]
    fn the_page_keeps_only_the_recent_threads() {
        let threads = (0..30).map(|n| {
            Change::Thread(Thread { id: format!("{n}").into(), updated_at: Timestamp(n), ..fixtures::thread("a") })
        });
        let replica = with(threads);
        let rows = replica.board(&fixtures::thread("a").workspace);
        assert_eq!(rows.len(), RECENT);
        assert_eq!(rows[0].at, Timestamp(29));
    }
}
