//! What a thread becomes when its process or the engine stopped, and how it goes on.

use crate::*;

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
            return Err(wrong_state("the thread is not interrupted"));
        }
        if self.start_unread(id)? {
            return Ok(());
        }
        // A pass that the login stopped did not read the whole pull request.
        if let Some(pass) = self.last_turn(id).filter(|turn| turn.state.is_signed_out())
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
        let turn = self.id();
        self.start_turn(thread, turn, Origin::You, "Continue.".into(), Vec::new(), SendWhen::Now)
    }

    /// What stopped for the login after `since` goes on. A study of an error starts again from its page.
    pub(super) fn signed_in(&mut self, since: Timestamp) -> Result<(), Refusal> {
        let is_open = |pull: &PullId| self.state.pulls.get(pull).is_some_and(|pull| pull.state == PullState::Open);
        let is_stopped = |thread: &&Thread| {
            let is_out = thread.status.is_signed_out() && thread.updated_at >= since;
            let has_work = thread.kind != ThreadKind::Maintain && thread.reviewed().is_none_or(is_open);
            is_out && has_work && !thread.archived
        };
        let stopped: Vec<ThreadId> =
            self.state.threads.values().filter(is_stopped).map(|thread| thread.id.clone()).collect();
        stopped.iter().try_for_each(|thread| self.resume(thread))
    }
}
