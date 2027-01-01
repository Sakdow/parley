//! What a thread becomes when its process or the engine stopped, and how it goes on.

use crate::*;
use std::time::Duration;

/// The clock of the plan is not the clock of this computer. A turn that starts too soon hits the same limit again.
const LIMIT_MARGIN: Duration = Duration::from_secs(3);
/// The minutes before each new start of a thread that the app started alone and that failed: the network is not back,
/// or the plan does not start again yet. After the last one, the user decides.
const TRY_AGAIN: [u64; 6] = [1, 2, 5, 15, 30, 60];

const NOT_CUT: &str = "the thread is not interrupted";
/// What Claude reads to go on with the work that stopped.
const GO_ON: &str = "Continue.";

impl Draft<'_> {
    /// The engine starts. The processes of the last run are gone.
    pub(super) fn recover(&mut self) {
        let calls: Vec<Step> = self.state.calls.values().cloned().collect();
        for step in calls {
            self.end_call(step, None, ToolState::Failed);
        }
        let open: Vec<Turn> = self.state.turns.values().filter(|t| t.state.is_open()).cloned().collect();
        for turn in open {
            let thread = turn.thread.clone();
            self.put(Change::Turn(match turn.state {
                TurnState::Queued => Turn { sent: false, ..turn },
                _ => {
                    let refusal = Refusal::new(RefusalCode::Failed, "the engine stopped before Claude answered");
                    let failure = self.is_unread(&turn).then_some(TurnFailure::NotSent(refusal));
                    self.cut(Turn { state: TurnState::Interrupted, ended_at: Some(self.now), failure, ..turn })
                }
            }));
            if let Ok(thread) = self.thread(&thread) {
                self.put(Change::Thread(Thread {
                    status: ThreadStatus::Interrupted { at: self.now },
                    activity: Activity::Quiet,
                    ..thread
                }));
            }
        }
        self.hold_answers();
        let threads: Vec<ThreadId> = self.state.threads.keys().cloned().collect();
        for thread in threads {
            self.expire_permissions(&thread);
            let _ = self.settle_launched(&thread);
        }
        let linked: Vec<ThreadId> =
            self.state.threads.values().filter(|t| !t.remote.is_off()).map(|thread| thread.id.clone()).collect();
        for thread in linked {
            if let Ok(thread) = self.thread(&thread) {
                self.put(Change::Thread(Thread { remote: Remote::Off, ..thread }));
            }
        }
        self.release_messages();
        self.release_comments();
        self.fail_deliveries();
        self.stop_works();
    }

    /// Claude did nothing in this turn, so nothing shows that it has the message.
    pub(super) fn is_unread(&self, turn: &Turn) -> bool {
        turn.origin != Origin::Background && turn.reply.is_none() && !self.state.next_step.contains_key(&turn.id)
    }

    /// The process stopped during this turn. A message that Claude did not read goes back in front of the ones that wait.
    pub(super) fn cut(&self, turn: Turn) -> Turn {
        let mut others = self.open_turns(&turn.thread).into_iter();
        if turn.is_not_sent() && others.any(|other| other.index > turn.index) {
            return Turn { state: TurnState::Queued, sent: false, ended_at: None, ..turn };
        }
        turn
    }

    pub fn resume(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        let is_cut = matches!(thread.status, ThreadStatus::Interrupted { .. } | ThreadStatus::Failed { .. });
        if !is_cut && !self.work_stopped(id) {
            if !self.is_paused(id) {
                return Err(wrong_state(NOT_CUT));
            }
            // Without the wait for the end of its limit, the turn goes on as one that failed.
            if !self.last_ended(id).is_some_and(|turn| turn.state.is_limited()) {
                return self.go_on_after_a_pause(thread);
            }
        }
        if self.start_unread(id)? {
            return Ok(());
        }
        // A pass that the login, a limit or a start of the app stopped did not read the whole pull request.
        let is_short = |turn: &Turn| turn.state.is_signed_out() || turn.state.is_limited() || thread.tries > 0;
        if let Some(pass) = self.last_turn(id).filter(is_short)
            && let Origin::Review { pull } = &pass.origin
            && self.pull(pull)?.review.conclusion.is_none()
        {
            self.review_started(&pass.origin)?;
            self.close_notices(pull);
            let turn = self.id();
            return self.start_turn(thread, turn, pass.origin, pass.text, Vec::new(), SendWhen::AfterTurn);
        }
        // The message that the process did not read comes before the ones that wait.
        let first = self.open_turns(id).into_iter().next();
        if let Some(cut) = first.filter(Turn::is_not_sent) {
            return self.begin(thread, cut);
        }
        // Claude has nothing to continue when it did not get the last message.
        if self.last_ended(id).is_some_and(|turn| turn.is_not_sent()) {
            return self.send_again(id);
        }
        // Claude has a summary to write from its start, and nothing to continue.
        let again = self.last_ended(id).filter(|turn| turn.summarizes() && !turn.summarized);
        let (text, attachments) = again.map_or((GO_ON.into(), Vec::new()), |turn| (turn.text, turn.attachments));
        // The last start of the app did nothing, so this one takes its place.
        let is_empty = |turn: &Turn| turn.text == text && thread.work.is_none() && self.only_failed(turn);
        if let Some(failed) = self.last_ended(id).filter(|turn| thread.tries > 0 && is_empty(turn)) {
            self.put(Change::TurnGone(failed.thread, failed.id));
        }
        let turn = self.id();
        self.start_turn(thread, turn, Origin::You, text, attachments, SendWhen::Now)
    }

    /// The turn failed, and it holds at most the text of its failure.
    fn only_failed(&self, turn: &Turn) -> bool {
        let steps = self.state.next_step.get(&turn.id).copied().unwrap_or_default();
        matches!(turn.state, TurnState::Failed { .. }) && steps <= 1
    }

    fn is_paused(&self, id: &ThreadId) -> bool {
        let (Ok(thread), Some(last)) = (self.thread(id), self.last_ended(id)) else { return false };
        self.open_turns(id).is_empty() && thread.is_paused(&last)
    }

    /// The messages that the stop took out of the queue leave again, in their order. Without one, Claude continues.
    fn go_on_after_a_pause(&mut self, thread: Thread) -> Result<(), Refusal> {
        let turns = self.state.turns.values().filter(|turn| turn.thread == thread.id && turn.is_held());
        let held: Vec<Turn> = turns.cloned().collect();
        if held.is_empty() {
            let turn = self.id();
            return self.start_turn(thread, turn, Origin::You, GO_ON.into(), Vec::new(), SendWhen::Now);
        }
        for turn in held {
            self.put(Change::Turn(Turn { state: TurnState::Queued, ended_at: None, ..turn }));
        }
        self.start_next(&thread.id)
    }

    /// What stopped for the login after `since` goes on. A study of an error starts again from its page.
    pub(super) fn signed_in(&mut self, since: Timestamp) -> Result<(), Refusal> {
        let is_stopped = |thread: &&Thread| {
            let is_out = thread.status.is_signed_out() && thread.updated_at >= since;
            is_out && self.has_work_left(thread) && !thread.archived
        };
        let stopped: Vec<ThreadId> =
            self.state.threads.values().filter(is_stopped).map(|thread| thread.id.clone()).collect();
        stopped.iter().try_for_each(|thread| self.resume(thread))
    }

    fn has_work_left(&self, thread: &Thread) -> bool {
        let is_open = |pull: &PullId| self.state.pulls.get(pull).is_some_and(|pull| pull.state == PullState::Open);
        thread.kind != ThreadKind::Maintain && thread.reviewed().is_none_or(is_open)
    }

    /// The thread keeps the time, so it goes on after a restart of the engine too.
    pub(super) fn wait_for_limit(&mut self, thread: Thread, until: Timestamp) {
        if thread.status.is_limited() && until > self.now && self.has_work_left(&thread) {
            self.put(Change::Thread(Thread { goes_on_at: Some(until + LIMIT_MARGIN), tries: 0, ..thread }));
        }
    }

    /// When the app starts the thread again after `turn`, a start of the app that failed. The start of a user has no
    /// such time.
    pub(super) fn tries_again_at(&self, thread: &Thread, turn: &Turn, state: &TurnState) -> Option<Timestamp> {
        let has_failed = matches!(state, TurnState::Failed { .. }) && !state.is_signed_out();
        let is_too_large = matches!(turn.failure, Some(TurnFailure::Memory(_)));
        let pause = TRY_AGAIN.get((thread.tries as usize).checked_sub(1)?)?;
        let tries_again = has_failed && !is_too_large && self.has_work_left(thread);
        tries_again.then(|| self.now + Duration::from_secs(pause * 60))
    }

    /// A thread that leaves the archive before its time waits again. After this time, the user says when it goes on.
    pub(super) fn waits_again(&self, thread: &mut Thread) {
        let at = thread.goes_on_at.take().filter(|at| *at > self.now && thread.status == ThreadStatus::Idle);
        let is_over = self.work_of(&thread.id).is_some_and(|work| work.is_done());
        let last = self.last_ended(&thread.id).filter(|_| !is_over && self.has_work_left(thread));
        if let (Some(at), Some(Turn { state: TurnState::Failed { reason }, .. })) = (at, last) {
            thread.status = ThreadStatus::Failed { reason };
            thread.goes_on_at = Some(at);
        }
    }

    /// Each thread starts one time. The next limit, or a failure, gives it the next time. `lifted`: the limit ended
    /// before its time.
    pub(super) fn limit_ended(&mut self, lifted: bool) {
        let is_early = |thread: &Thread| lifted && thread.status.is_limited();
        let is_due = |thread: &&Thread| thread.goes_on().is_some_and(|at| at <= self.now || is_early(thread));
        let due: Vec<Thread> = self.state.threads.values().filter(is_due).cloned().collect();
        for thread in due {
            let (id, tries) = (thread.id.clone(), thread.tries + 1);
            let has_work = self.has_work_left(&thread);
            self.put(Change::Thread(Thread { goes_on_at: None, ..thread }));
            if !has_work {
                continue;
            }
            let (changes, effects) = (self.out.changes.len(), self.out.effects.len());
            match self.resume(&id).and_then(|()| self.thread(&id)) {
                Ok(thread) => self.put(Change::Thread(Thread { tries, ..thread })),
                // The others go on. The user sees why when they continue this one.
                Err(_) => {
                    self.out.changes.truncate(changes);
                    self.out.effects.truncate(effects);
                }
            }
        }
    }
}
