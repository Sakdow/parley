//! The conversation goes back to one of its turns, in its thread or in a new one. The core forgets finished turns, so
//! the engine reads them and finds the message of Claude where the conversation parts.

use crate::*;

impl Draft<'_> {
    pub fn rewind(&mut self, thread: ThreadId, turn: TurnId, files: bool, text: Option<String>) -> Result<(), Refusal> {
        self.thread(&thread)?;
        if self.running_turn(&thread).is_some() {
            return Err(wrong_state("stop the turn before you go back in the conversation"));
        }
        if text.as_ref().is_some_and(|text| text.trim().is_empty()) {
            return Err(Refusal::new(RefusalCode::Invalid, "the message is empty"));
        }
        let end = self.next_index(&thread);
        self.run(Effect::Rewind { thread, turn, end, files, text });
        Ok(())
    }

    pub fn branch(&mut self, id: ThreadId, thread: ThreadId, turn: TurnId) -> Result<(), Refusal> {
        self.thread(&thread)?;
        if !self.state.threads.contains_key(&id) {
            self.run(Effect::Branch { id, thread, turn });
        }
        Ok(())
    }

    /// The next start of Claude Code keeps the conversation until `at`. Without `at`, a new conversation starts.
    pub(super) fn rewound(
        &mut self,
        thread: &ThreadId,
        at: Option<String>,
        (dropped, stay): (Vec<TurnId>, Vec<LeftFile>),
        next: Option<Again>,
    ) -> Result<(), Refusal> {
        let mut thread = self.thread(thread)?;
        for file in stay {
            if !thread.unseen.contains(&file.path) {
                thread.unseen.push(file.path.clone());
            }
            thread.left.retain(|old| (&old.repo, &old.path) != (&file.repo, &file.path) || old.turn < file.turn);
            if !thread.left.iter().any(|old| (&old.repo, &old.path) == (&file.repo, &file.path)) {
                thread.left.push(file);
            }
        }
        for turn in dropped {
            self.put(Change::TurnGone(thread.id.clone(), turn));
        }
        let thread = match at {
            Some(message) => Thread { resume_at: Some(ResumeAt { message, fork: false }), ..thread },
            None => Thread { session: None, resume_at: None, ..thread },
        };
        self.put(Change::Thread(thread.clone()));
        let Some(Again { text, attachments, step }) = next else { return Ok(()) };
        if let Some((key, starts)) = step {
            let note = StepNote { text: text.trim().into(), attachments: attachments.clone() };
            if self.restart_step(&thread.id, (&key, starts), note)? {
                return Ok(());
            }
        }
        let turn = self.id();
        self.start_turn(thread, turn, Origin::You, text, attachments, SendWhen::Now)
    }

    /// The new thread works in the same folder, with the same choices. Its first start gives it its own conversation. It
    /// is about the same pull request or ticket, but the review and the steps stay with the first thread.
    pub(super) fn branched(
        &mut self,
        id: ThreadId,
        from: ThreadId,
        (turn, answered): (u32, u32),
        at: String,
    ) -> Result<(), Refusal> {
        if self.state.threads.contains_key(&id) {
            return Ok(());
        }
        let old = self.thread(&from)?;
        let (pull, work) = (old.reviewed().cloned(), old.worked().cloned());
        let thread = self.new_thread(NewThread {
            id,
            workspace: old.workspace.clone(),
            subjects: old.subjects.clone(),
            mode: old.mode,
            model: old.model.clone(),
            effort: old.effort,
        });
        self.put(Change::Thread(Thread {
            title: old.title,
            session: old.session,
            cwd: old.cwd,
            folders: old.folders,
            muted: old.muted,
            unseen: old.unseen,
            resume_at: Some(ResumeAt { message: at, fork: true }),
            branched_from: Some(Branched { thread: from, turn, answered: Some(answered), pull, work }),
            draft: None,
            ..thread
        }));
        Ok(())
    }
}
