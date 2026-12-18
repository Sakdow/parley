use crate::*;
use std::time::Duration;

impl Draft<'_> {
    /// The thread that holds the conversation of a review. One for each pull request.
    fn review_thread(&mut self, pull: &mut Pull, workspace: &WorkspaceId) -> Result<Thread, Refusal> {
        if let Some(id) = &pull.review.thread
            && let Ok(thread) = self.thread(id)
        {
            return Ok(thread);
        }
        let mut subjects = vec![Subject::Pull { pull: pull.id.clone() }];
        subjects.extend(pull.repo.clone().map(|repo| Subject::Repo { repo }));
        let thread = self.new_thread(NewThread {
            id: self.id(),
            workspace: workspace.clone(),
            subjects,
            mode: Mode::Auto,
            model: None,
            effort: None,
        });
        let thread = Thread { kind: ThreadKind::Review { pull: pull.id.clone() }, title: pull.title.clone(), ..thread };
        pull.review.thread = Some(thread.id.clone());
        self.put(Change::Thread(thread.clone()));
        Ok(thread)
    }

    pub fn launch_review(&mut self, launch: ReviewLaunch) -> Result<(), Refusal> {
        if launch.objectives.is_empty() {
            return Err(Refusal::new(RefusalCode::Invalid, "choose an objective"));
        }
        let mut pull = self.pull(&launch.pull)?;
        let thread = self.review_thread(&mut pull, &launch.workspace)?;
        pull.review.stage = ReviewStage::Running;
        self.put(Change::Pull(Box::new(pull.clone())));
        self.run(Effect::FetchPull { pull: pull.id.clone() });
        for (position, draft) in launch.objectives.into_iter().enumerate() {
            let turn: TurnId = self.id();
            let again = self.unanswered(&pull.id, &draft.title);
            let objective = Objective {
                id: again.unwrap_or_else(|| self.id()),
                pull: pull.id.clone(),
                title: draft.title.clone(),
                detail: draft.detail.clone(),
                repos: launch.repos.clone(),
                turn: Some(turn.clone()),
                prompt: launch.prompt.clone().filter(|text| !text.trim().is_empty()),
                answer: None,
                at: self.now + Duration::from_millis(position as u64),
            };
            let origin = Origin::Objective { objective: objective.id.clone() };
            self.put(Change::Objective(objective));
            let thread = self.thread(&thread.id)?;
            self.start_turn(thread, turn, origin, draft.title, Vec::new(), SendWhen::AfterTurn)?;
        }
        self.close_notices(&pull.id);
        Ok(())
    }

    /// An objective of the pull request with this title that has no answer and no open turn. A new launch gives it a
    /// new turn, so the list does not show it twice.
    fn unanswered(&self, pull: &PullId, title: &str) -> Option<ObjectiveId> {
        let closed = |turn: &Option<TurnId>| {
            turn.as_ref().and_then(|turn| self.state.turns.get(turn)).is_none_or(|turn| !turn.state.is_open())
        };
        let same = |o: &&Objective| &o.pull == pull && o.title == title && o.answer.is_none() && closed(&o.turn);
        self.state.objectives.values().find(same).map(|objective| objective.id.clone())
    }

    /// An objective that starts makes its review run, even if a stop left the review without its stage.
    pub fn objective_started(&mut self, origin: &Origin) -> Result<(), Refusal> {
        let Origin::Objective { objective } = origin else { return Ok(()) };
        let Some(pull) = self.state.objectives.get(objective).map(|objective| objective.pull.clone()) else {
            return Ok(());
        };
        let mut pull = self.pull(&pull)?;
        if pull.review.stage != ReviewStage::Running {
            pull.review.stage = ReviewStage::Running;
            self.put(Change::Pull(Box::new(pull)));
        }
        Ok(())
    }

    /// A turn of a review ended. If it was the last one, the messages wait for the user. After a turn that did not
    /// finish, the next objectives would meet the same failure, so they stop and the user launches the review again.
    pub fn review_turn_ended(&mut self, thread: &ThreadId, finished: bool) -> Result<(), Refusal> {
        let running = |p: &&Pull| p.review.thread.as_ref() == Some(thread) && p.review.stage == ReviewStage::Running;
        let Some(mut pull) = self.state.pulls.values().find(running).cloned() else { return Ok(()) };
        if !finished {
            for turn in self.open_turns(thread).into_iter().filter(|turn| turn.state == TurnState::Queued) {
                self.put(Change::Turn(Turn { state: TurnState::Stopped, ended_at: Some(self.now), ..turn }));
            }
        }
        if !self.open_turns(thread).is_empty() {
            return Ok(());
        }
        let count = self.drafts_of(&pull.id).iter().filter(|m| !m.aside).count() as u32;
        if !finished && count == 0 {
            pull.review.stage = ReviewStage::New;
            self.put(Change::Pull(Box::new(pull)));
            return Ok(());
        }
        pull.review.stage = ReviewStage::Ready;
        self.put(Change::Pull(Box::new(pull.clone())));
        let workspace = self.thread(thread)?.workspace;
        self.ask(workspace, Some(thread.clone()), None, DecisionKind::MessagesReady { pull: pull.id, count });
        Ok(())
    }

    pub fn all_messages(&self, pull: &PullId) -> Vec<ReviewMessage> {
        let mut ids: Vec<MessageId> =
            self.state.messages.values().filter(|m| &m.pull == pull).map(|m| m.id.clone()).collect();
        for change in &self.out.changes {
            if let Change::Message(message) = change
                && &message.pull == pull
                && !ids.contains(&message.id)
            {
                ids.push(message.id.clone());
            }
        }
        ids.iter().filter_map(|id| self.message(id).ok()).collect()
    }

    fn drafts_of(&self, pull: &PullId) -> Vec<ReviewMessage> {
        self.all_messages(pull).into_iter().filter(|m| m.state.is_editable()).collect()
    }

    pub fn join_review(&mut self, pull: &PullId, thread: &ThreadId) -> Result<(), Refusal> {
        let target = self.thread(thread)?;
        if target.is_review() {
            return Err(wrong_state("a review cannot be joined to another review"));
        }
        let joined = self.pull(pull)?.review.joined;
        if joined.as_ref() == Some(thread) {
            return Ok(());
        }
        if joined.is_some() {
            self.detach_review(pull)?;
        }
        let mut pull = self.pull(pull)?;
        pull.review.joined = Some(thread.clone());
        let mut target = self.thread(thread)?;
        let subject = Subject::Pull { pull: pull.id.clone() };
        if !target.subjects.contains(&subject) {
            target.subjects.push(subject);
        }
        self.note(thread, Origin::Joined { pull: pull.id.clone() });
        self.run(Effect::Reconfigure { thread: thread.clone() });
        self.put(Change::Thread(target));
        self.put(Change::Pull(Box::new(pull)));
        Ok(())
    }

    pub fn detach_review(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let mut pull = self.pull(pull)?;
        let Some(thread) = pull.review.joined.take() else { return Ok(()) };
        if let Ok(mut thread) = self.thread(&thread) {
            thread.subjects.retain(|s| s != &Subject::Pull { pull: pull.id.clone() });
            self.note(&thread.id, Origin::Detached { pull: pull.id.clone() });
            self.run(Effect::Reconfigure { thread: thread.id.clone() });
            self.put(Change::Thread(thread));
        }
        self.put(Change::Pull(Box::new(pull)));
        Ok(())
    }

    /// A work thread about my own pull request. The user writes the first message.
    pub fn treat_pull(&mut self, pull: &PullId, workspace: WorkspaceId) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        if let Some(joined) = &pull.review.joined
            && self.thread(joined).is_ok_and(|t| !t.archived)
        {
            return Ok(());
        }
        let thread = self.new_thread(NewThread {
            id: self.id(),
            workspace,
            subjects: pull.repo.clone().map(|repo| Subject::Repo { repo }).into_iter().collect(),
            mode: self.state.settings.claude.mode,
            model: None,
            effort: None,
        });
        let thread = Thread { title: pull.title.clone(), ..thread };
        self.put(Change::Thread(thread.clone()));
        self.join_review(&pull.id, &thread.id)
    }

    pub fn add_own_message(
        &mut self,
        pull: PullId,
        anchor: Anchor,
        kind: MessageKind,
        text: String,
    ) -> Result<(), Refusal> {
        let mut owner = self.pull(&pull)?;
        self.put(Change::Message(ReviewMessage {
            id: self.id(),
            pull,
            objective: None,
            anchor,
            kind,
            title: crate::thread::title_from(&text),
            text,
            original: None,
            proof: None,
            aside: false,
            state: MessageState::Draft,
            at: self.now,
        }));
        if matches!(owner.review.stage, ReviewStage::New | ReviewStage::Sent) {
            owner.review.stage = ReviewStage::Ready;
            self.put(Change::Pull(Box::new(owner)));
        }
        Ok(())
    }

    pub fn edit_message(&mut self, id: &MessageId, edit: impl FnOnce(&mut ReviewMessage)) -> Result<(), Refusal> {
        let mut message = self.message(id)?;
        if !message.state.is_editable() {
            return Err(wrong_state("the message left already"));
        }
        edit(&mut message);
        self.put(Change::Message(message));
        Ok(())
    }

    /// Sends a message of the review to the thread that corrects the code.
    pub fn fix(&mut self, id: &MessageId, target: FixTarget) -> Result<(), Refusal> {
        let message = self.message(id)?;
        let pull = self.pull(&message.pull)?;
        let thread = match target {
            FixTarget::Joined => pull
                .review
                .joined
                .clone()
                .ok_or_else(|| Refusal::new(RefusalCode::NotFound, "the review is not joined to a thread"))?,
            FixTarget::Thread { thread } => thread,
            FixTarget::New { workspace, thread } => {
                let new = self.new_thread(NewThread {
                    id: thread,
                    workspace,
                    subjects: pull.repo.clone().map(|repo| Subject::Repo { repo }).into_iter().collect(),
                    mode: self.state.settings.claude.mode,
                    model: None,
                    effort: None,
                });
                let id = new.id.clone();
                self.put(Change::Thread(Thread { title: pull.title.clone(), ..new }));
                id
            }
        };
        self.join_review(&pull.id, &thread)?;
        let thread = self.thread(&thread)?;
        let turn = self.id();
        self.start_turn(
            thread,
            turn,
            Origin::Fix { message: id.clone() },
            message.text,
            Vec::new(),
            SendWhen::AfterTurn,
        )
    }

    /// The messages leave after a delay, so the user can cancel.
    pub fn hold_messages(&mut self, pull: &PullId, ids: Vec<MessageId>, whole: bool) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        if pull.mine && whole && pull.review.verdict != Verdict::Comment {
            return Err(wrong_state("the forge refuses this verdict on your own pull request"));
        }
        let at = self.now + Duration::from_secs(self.state.settings.review.hold_secs.into());
        let ids = if whole {
            self.drafts_of(&pull.id)
                .into_iter()
                .filter(|m| !m.aside && m.state != MessageState::Lost)
                .map(|m| m.id)
                .collect()
        } else {
            ids
        };
        let empty =
            ids.is_empty() && !(whole && (!pull.review.general.is_empty() || pull.review.verdict != Verdict::Comment));
        if empty {
            return Err(Refusal::new(RefusalCode::Invalid, "no message is ready"));
        }
        for id in ids {
            self.edit_message(&id, |m| m.state = MessageState::Held { at })?;
        }
        let whole = whole || matches!(pull.review.send, SendState::Held { whole: true, .. });
        self.run(Effect::Hold { pull: pull.id.clone(), at });
        self.set_send(pull, SendState::Held { at, whole });
        Ok(())
    }

    fn set_send(&mut self, mut pull: Pull, send: SendState) {
        pull.review.send = send;
        self.put(Change::Pull(Box::new(pull)));
    }

    fn held_messages(&self, pull: &PullId) -> Vec<ReviewMessage> {
        self.all_messages(pull).into_iter().filter(|m| matches!(m.state, MessageState::Held { .. })).collect()
    }

    pub fn cancel_send(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        if !matches!(pull.review.send, SendState::Held { .. }) {
            return Err(Refusal::new(RefusalCode::Expired, "the messages left already"));
        }
        for message in self.held_messages(&pull.id) {
            self.put(Change::Message(ReviewMessage { state: MessageState::Draft, ..message }));
        }
        self.set_send(pull, SendState::Idle);
        Ok(())
    }

    pub fn hold_elapsed(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        let SendState::Held { at, whole } = pull.review.send else { return Ok(()) };
        let last = at <= self.now;
        let due: Vec<_> = self
            .held_messages(&pull.id)
            .into_iter()
            .filter(|m| matches!(m.state, MessageState::Held { at } if at <= self.now))
            .collect();
        let whole = whole && last;
        if due.is_empty() && !whole {
            return Ok(());
        }
        let messages = due.iter().map(|m| m.id.clone()).collect();
        for message in due {
            self.put(Change::Message(ReviewMessage { state: MessageState::Sending, ..message }));
        }
        self.run(Effect::SendReview { pull: pull.id.clone(), messages, whole });
        if last {
            self.set_send(pull, SendState::Sending);
        }
        Ok(())
    }

    pub fn messages_sent(&mut self, pull: &PullId, sent: Vec<(MessageId, u64)>, whole: bool) -> Result<(), Refusal> {
        for (id, remote) in sent {
            let message = self.message(&id)?;
            self.put(Change::Message(ReviewMessage { state: MessageState::Sent { at: self.now, remote }, ..message }));
        }
        let mut pull = self.pull(pull)?;
        pull.review.sent_at = Some(self.now);
        if pull.review.send == SendState::Sending {
            pull.review.send = SendState::Idle;
        }
        if whole {
            pull.review.general.clear();
        }
        if self.drafts_of(&pull.id).iter().all(|m| m.aside || m.state == MessageState::Lost) {
            pull.review.stage = ReviewStage::Sent;
            self.close_notices(&pull.id);
        }
        self.put(Change::Pull(Box::new(pull)));
        Ok(())
    }

    pub fn send_failed(&mut self, pull: &PullId, messages: Vec<MessageId>, reason: &str) -> Result<(), Refusal> {
        for id in messages {
            let message = self.message(&id)?;
            let state = MessageState::Failed { reason: reason.into() };
            self.put(Change::Message(ReviewMessage { state, ..message }));
        }
        let pull = self.pull(pull)?;
        self.set_send(pull, SendState::Failed { reason: reason.into() });
        Ok(())
    }

    /// The forge deletes a review as a whole, so its other messages become drafts too.
    pub fn take_back(&mut self, message: &MessageId) -> Result<(), Refusal> {
        let message = self.message(message)?;
        let MessageState::Sent { remote, .. } = message.state else {
            return Err(wrong_state("the message is not sent"));
        };
        self.run(Effect::TakeBack { pull: message.pull, remote });
        Ok(())
    }

    pub fn taken_back(&mut self, pull: &PullId, remotes: &[u64]) -> Result<(), Refusal> {
        for message in self.all_messages(pull) {
            if matches!(message.state, MessageState::Sent { remote, .. } if remotes.contains(&remote)) {
                self.put(Change::Message(ReviewMessage { state: MessageState::Draft, ..message }));
            }
        }
        let mut pull = self.pull(pull)?;
        pull.review.stage = ReviewStage::Ready;
        self.put(Change::Pull(Box::new(pull)));
        Ok(())
    }

    /// After a new start, a held message is a draft again: nobody was there to cancel it.
    pub fn release_messages(&mut self) {
        let held: Vec<_> =
            self.state.messages.values().filter(|m| matches!(m.state, MessageState::Held { .. })).cloned().collect();
        for message in held {
            self.put(Change::Message(ReviewMessage { state: MessageState::Draft, ..message }));
        }
        let held = self.state.pulls.values().filter(|p| matches!(p.review.send, SendState::Held { .. }));
        for pull in held.cloned().collect::<Vec<_>>() {
            self.set_send(pull, SendState::Idle);
        }
        let running: Vec<Pull> =
            self.state.pulls.values().filter(|p| p.review.stage == ReviewStage::Running).cloned().collect();
        for mut pull in running {
            let written = self.all_messages(&pull.id).iter().any(|m| m.state.is_editable());
            pull.review.stage = if written { ReviewStage::Ready } else { ReviewStage::New };
            self.put(Change::Pull(Box::new(pull)));
        }
    }

    pub fn anchors_moved(&mut self, moves: Vec<(MessageId, Option<Anchor>)>) {
        for (id, anchor) in moves {
            let Ok(message) = self.message(&id) else { continue };
            if !message.state.is_editable() {
                continue;
            }
            self.put(Change::Message(match anchor {
                Some(anchor) => ReviewMessage { anchor, state: MessageState::Draft, ..message },
                None => ReviewMessage { state: MessageState::Lost, ..message },
            }));
        }
    }

    pub fn pull_seen(
        &mut self,
        pull: Pull,
        notice: Option<PullNotice>,
        workspace: Option<WorkspaceId>,
    ) -> Result<(), Refusal> {
        let old = self.state.pulls.get(&pull.id);
        let pull = Pull { review: old.map(|p| p.review.clone()).unwrap_or_default(), ..pull };
        let closed = pull.state != PullState::Open;
        if old != Some(&pull) {
            if old.is_some_and(|o| o.head.sha != pull.head.sha) && pull.review.thread.is_some() {
                self.run(Effect::FetchPull { pull: pull.id.clone() });
            }
            self.put(Change::Pull(Box::new(pull.clone())));
        }
        if closed {
            self.close_notices(&pull.id);
        } else if let (Some(PullNotice::Arrived), Some(workspace)) = (notice, workspace) {
            self.ask(workspace, None, None, DecisionKind::PullArrived { pull: pull.id });
        }
        Ok(())
    }

    /// The pull requests without a local clone take this repository, if its remote is theirs. Their review threads
    /// then work in it.
    pub fn clone_opened(&mut self, repo: &Repo) -> Result<(), Refusal> {
        let Some(slug) = repo.slug.as_deref() else { return Ok(()) };
        let waiting: Vec<Pull> = self
            .state
            .pulls
            .values()
            .filter(|pull| pull.repo.is_none() && pull.slug.eq_ignore_ascii_case(slug))
            .map(|pull| Pull { repo: Some(repo.id.clone()), ..pull.clone() })
            .collect();
        for pull in waiting {
            if let Some(thread) = &pull.review.thread {
                let mut thread = self.thread(thread)?;
                if thread.repos().next().is_none() {
                    thread.subjects.push(Subject::Repo { repo: repo.id.clone() });
                    self.put(Change::Thread(thread));
                }
            }
            self.put(Change::Pull(Box::new(pull)));
        }
        Ok(())
    }
}
