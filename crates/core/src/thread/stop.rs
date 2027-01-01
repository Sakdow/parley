//! The user stops a thread or its subagents.

use crate::*;

impl Draft<'_> {
    pub fn stop_thread(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        self.hold_starts(id);
        if self.open_turns(id).is_empty() && self.agents_work(id) {
            self.stop_agents(id, None)?;
        }
        self.stop(id)?;
        // The messages that only waited have no end, and neither has the work of a subagent.
        if self.running_turn(id).is_none() {
            self.review_turn_ended(id, false)?;
            self.work_turn_ended(id, false)?;
            self.study_ended(id)?;
        }
        Ok(())
    }

    pub fn stop(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let mut thread = self.thread(id)?;
        let open = self.open_turns(id);
        if open.iter().any(|turn| turn.sent) {
            self.run(Effect::Interrupt { thread: id.clone() });
        }
        for turn in open.into_iter().filter(|turn| turn.state == TurnState::Queued) {
            // Claude did not read it, even when Claude Code had it.
            self.put(Change::Turn(Turn { state: TurnState::Stopped, sent: false, ended_at: Some(self.now), ..turn }));
        }
        self.expire_permissions(id);
        if self.running_turn(id).is_none() {
            thread.status = ThreadStatus::Idle;
            (thread.goes_on_at, thread.tries) = (None, 0);
            self.put(Change::Thread(thread));
        }
        Ok(())
    }

    /// Stops the subagents in the background, or the call that `only` names: a subagent or a command. They show as
    /// stopped at once. Claude Code ends each one after it.
    pub fn stop_agents(&mut self, id: &ThreadId, only: Option<String>) -> Result<(), Refusal> {
        let is_wanted = |tool: &ToolStep| {
            let is_named = match &only {
                Some(call) => call == tool.agent(),
                None => tool.verb == ToolVerb::Agent,
            };
            is_named && tool.background && !tool.stopped
        };
        let working =
            |step: &&Step| &step.thread == id && matches!(&step.body, StepBody::Tool(tool) if is_wanted(tool));
        let steps: Vec<Step> = self.state.calls.values().filter(working).cloned().collect();
        if steps.is_empty() {
            return Err(wrong_state("nothing to stop works in the background"));
        }
        let mut agent = None;
        for step in steps {
            if let StepBody::Tool(tool) = &step.body {
                agent = only.as_ref().map(|_| tool.call.clone());
                let tool = ToolStep { stopped: true, ..tool.clone() };
                self.put(Change::Step(Step { body: StepBody::Tool(tool), ..step }));
            }
        }
        self.run(Effect::StopAgents { thread: id.clone(), agent });
        Ok(())
    }

    /// The user stopped `turn` before Claude read its message. A step keeps the words for its next start.
    pub(super) fn unread(&mut self, thread: Thread, turn: Turn) -> Result<(), Refusal> {
        if !self.step_keeps(&turn) {
            return self.end_turn(thread, Turn { sent: false, ..turn }, TurnState::Stopped, None);
        }
        let id = thread.id.clone();
        self.put(Change::Thread(Thread { status: ThreadStatus::Idle, activity: Activity::Quiet, ..thread }));
        // The user can write between the stop and this answer.
        self.start_next(&id)?;
        self.work_turn_ended(&id, false)?;
        self.settle_status(&id)
    }
}
