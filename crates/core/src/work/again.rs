//! A step that starts again, with the words that Claude did not read.

use super::*;

impl Draft<'_> {
    /// The step runs again with the note of the user. The results after it stay, and show that they can be wrong.
    pub fn redo_step(&mut self, id: &WorkId, key: &str, note: &str) -> Result<(), Refusal> {
        let mut work = self.work(id)?;
        if work.step(key).ok_or_else(|| missing("step", key))?.runs == 0 {
            return Err(wrong_state("this step did not start"));
        }
        let sends = |step: &&WorkStep| {
            let is_wrong = step.result.as_ref().is_some_and(StepResult::is_wrong);
            is_wrong && step.state == StepState::Asks && step.back.as_deref() == Some(key)
        };
        let by = work.steps.iter().find(sends).map(|step| step.key.clone());
        work.make_stale_after(key);
        if by.is_some() {
            send_back(&mut work, key, by);
        }
        (work.paused, work.ended_at) = (false, None);
        let note = note.trim().to_string();
        let waits = |turn: &Turn| turn.state == TurnState::Queued && turn.origin == Origin::You;
        let unread = self
            .not_sent(&work.thread)
            .into_iter()
            .chain(self.open_turns(&work.thread).into_iter().filter(waits))
            .collect();
        self.keep_words(&mut work, key, unread);
        if let Some(before) = work.then.take() {
            keep_note(&mut work, key, &before.step, StepNote { text: before.note, attachments: Vec::new() });
        }
        if !self.open_turns(&work.thread).is_empty() {
            self.stop(&work.thread)?;
        } else if self.agents_work(&work.thread) {
            self.stop_agents(&work.thread, None)?;
        }
        // The end of the turn that runs starts the step. Messages that only waited have no end.
        if self.running_turn(&work.thread).is_none() {
            return self.start_step(work, key, note);
        }
        self.keep_work(Work { then: Some(StepStart { step: key.into(), note }), ..work });
        Ok(())
    }

    /// The messages that Claude did not read go to the start of their step.
    fn keep_words(&mut self, work: &mut Work, key: &str, unread: Vec<Turn>) {
        for turn in unread {
            let at = work.step_of(&turn.id).map_or(key, |step| &step.key).to_string();
            for step in work.steps.iter_mut().filter(|step| step.turns.contains(&turn.id)) {
                step.turns.retain(|id| id != &turn.id);
                step.runs = step.runs.saturating_sub(u32::from(turn.step.as_ref() == Some(&step.key)));
            }
            keep_note(work, key, &at, StepNote { text: turn.text, attachments: turn.attachments });
            self.put(Change::TurnGone(turn.thread, turn.id));
        }
    }

    /// Claude did not read this message, and the turn ends. The words go to the step that waits for this end to start
    /// again. Else the message was the start of a step, and this step did not start.
    pub(crate) fn step_keeps(&mut self, unread: &Turn) -> bool {
        let Some(mut work) = self.work_of(&unread.thread).filter(|work| !work.is_done()) else { return false };
        let next = work.then.as_ref().map(|next| next.step.clone());
        let Some(key) = next.or(unread.step.clone()).filter(|_| unread.origin == Origin::You) else { return false };
        self.keep_words(&mut work, &key, vec![unread.clone()]);
        if work.then.is_none() {
            not_started(&mut work, &key);
        }
        self.keep_work(work);
        true
    }

    /// The user stops the thread, so no step starts at the end of its turn. Each one keeps its words.
    pub(crate) fn hold_starts(&mut self, thread: &ThreadId) {
        let Some(mut work) = self.work_of(thread) else { return };
        if work.then.is_some() {
            self.hold_next(&mut work);
            self.keep_work(work);
        }
        let waits = |turn: &Turn| turn.state == TurnState::Queued && turn.step.is_some();
        for start in self.open_turns(thread).into_iter().filter(waits) {
            self.step_keeps(&start);
        }
    }

    /// The step that waits for the end of a turn does not start.
    pub(super) fn hold_next(&self, work: &mut Work) {
        let Some(next) = work.then.take() else { return };
        keep_note(work, &next.step, &next.step, StepNote { text: next.note, attachments: Vec::new() });
        self.settle(work, &next.step, StepState::Stopped);
        not_started(work, &next.step);
    }

    /// The last message that is over, if Claude does not have it.
    pub(crate) fn not_sent(&self, thread: &ThreadId) -> Option<Turn> {
        self.last_ended(thread).filter(|turn| turn.is_not_sent() && turn.origin == Origin::You)
    }

    /// The step whose start Claude did not read, when nothing else waits.
    fn unread_step(&self, thread: &ThreadId) -> Option<(Work, String)> {
        let work = self.work_of(thread).filter(|work| !work.is_done() && self.open_turns(thread).is_empty())?;
        let is_unread = |step: &&WorkStep| step.state == StepState::Stopped && step.started_at.is_none();
        let key = work.steps.iter().find(is_unread).map(|step| step.key.clone());
        let key = key.or_else(|| self.not_sent(thread)?.step)?;
        Some((work, key))
    }

    pub(super) fn is_unread_step(&self, thread: &ThreadId, key: &str) -> bool {
        self.unread_step(thread).is_some_and(|(_, unread)| unread == key)
    }

    /// The user goes on with a step that stopped before its start. `false`: there is no such step.
    pub(crate) fn start_unread(&mut self, thread: &ThreadId) -> Result<bool, Refusal> {
        let Some((mut work, key)) = self.unread_step(thread) else { return Ok(false) };
        let cut = self.not_sent(thread).into_iter().collect();
        self.keep_words(&mut work, &key, cut);
        self.start_step(work, &key, String::new()).map(|()| true)
    }

    /// The user writes and the start of a step still waits, so the step starts and has these words too. `false`: the
    /// message leaves alone.
    pub(crate) fn start_with(&mut self, message: &Outgoing) -> Result<bool, Refusal> {
        let Some((mut work, key)) = self.unread_step(&message.thread) else { return Ok(false) };
        let is_of_another = work.step_of(&message.turn).is_some_and(|step| step.key != key);
        if is_of_another || message.text.starts_with('/') {
            return Ok(false);
        }
        let cut = self.not_sent(&message.thread).into_iter().collect();
        self.keep_words(&mut work, &key, cut);
        let note = StepNote { text: message.text.trim().into(), attachments: message.attachments.clone() };
        keep_note(&mut work, &key, &key, note);
        let thread = self.thread(&message.thread)?;
        self.put(Change::Thread(Thread { draft: None, ..thread }));
        self.start_step_as(message.turn.clone(), work, &key, String::new()).map(|()| true)
    }

    /// The user changed the message that started a step, so the step starts again with the new words. `again` counts the
    /// starts of the step that left the conversation. Gives `false` when the work has no such step.
    pub(crate) fn restart_step(
        &mut self,
        thread: &ThreadId,
        (key, again): (&str, u32),
        note: StepNote,
    ) -> Result<bool, Refusal> {
        let Some(mut work) = self.work_of(thread) else { return Ok(false) };
        let is_first = work.steps.first().is_some_and(|step| step.key == key);
        let Some(step) = work.steps.iter_mut().find(|step| step.key == key && step.runs > 0) else { return Ok(false) };
        step.runs = step.runs.saturating_sub(again);
        let is_new = step.runs == 0;
        step.notes.push(note.clone());
        if is_first && is_new {
            work.note = note.text;
        }
        work.make_stale_after(key);
        work.paused = false;
        self.start_step(work, key, String::new()).map(|()| true)
    }
}

/// The next start of the step `at` has these words. If this step does not run again, they go to the step `key`.
fn keep_note(work: &mut Work, key: &str, at: &str, note: StepNote) {
    if note.text.is_empty() && note.attachments.is_empty() {
        return;
    }
    let mut runs: Vec<&mut WorkStep> = work.steps.iter_mut().skip_while(|step| step.key != key).collect();
    let place = runs.iter().position(|step| step.key == at).unwrap_or_default();
    if let Some(step) = runs.get_mut(place) {
        step.notes.push(note);
    }
}

/// Claude did not read the start of this step, so the step has to start again and not to go on.
fn not_started(work: &mut Work, key: &str) {
    if let Some(step) = work.steps.iter_mut().find(|step| step.key == key) {
        step.started_at = None;
    }
}
