use crate::*;
use std::time::Duration;

mod end;

/// The base and the head commit of the lines of a pull request.
pub(crate) fn commits(pull: &Pull) -> (String, String) {
    (pull.base.sha.clone(), pull.head.sha.clone())
}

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

    /// One pass of Claude on the pull request. The conclusion of the last pass goes: it speaks of older code.
    pub fn launch_review(&mut self, launch: ReviewLaunch) -> Result<(), Refusal> {
        let mut pull = self.pull(&launch.pull)?;
        if let Some(thread) = &pull.review.thread
            && self.open_turns(thread).iter().any(|turn| matches!(turn.origin, Origin::Review { .. }))
        {
            return Err(wrong_state("the review runs already"));
        }
        if launch.fresh {
            self.start_over(&mut pull)?;
        }
        let thread = self.review_thread(&mut pull, &launch.workspace)?;
        pull.review.intent = launch.intent.trim().into();
        pull.review.focus = launch.focus.trim().into();
        pull.review.repos = launch.repos;
        pull.review.conclusion = None;
        pull.review.stage = ReviewStage::Running;
        self.put(Change::Pull(Box::new(pull.clone())));
        self.run(Effect::FetchPull { pull: pull.id.clone() });
        let origin = Origin::Review { pull: pull.id.clone() };
        let turn = self.id();
        self.start_turn(thread, turn, origin, pull.title.clone(), Vec::new(), SendWhen::AfterTurn)?;
        self.close_notices(&pull.id);
        Ok(())
    }

    /// A question about a pull request needs its commits, as a pass does.
    pub fn talk_review(&mut self, pull: &PullId, workspace: &WorkspaceId) -> Result<(), Refusal> {
        let mut pull = self.pull(pull)?;
        let before = pull.review.thread.clone();
        let thread = self.review_thread(&mut pull, workspace)?;
        if before.as_ref() != Some(&thread.id) {
            self.run(Effect::FetchPull { pull: pull.id.clone() });
            self.put(Change::Pull(Box::new(pull)));
        }
        Ok(())
    }

    /// The conversation of the review goes to the archive, and the drafts of Claude go. The messages that left and
    /// the drafts of the user stay.
    fn start_over(&mut self, pull: &mut Pull) -> Result<(), Refusal> {
        if let Some(thread) = pull.review.thread.take() {
            self.archive(&thread)?;
        }
        for message in self.drafts_of(&pull.id).into_iter().filter(|message| message.original.is_some()) {
            self.put(Change::MessageGone(pull.id.clone(), message.id));
        }
        pull.review.general.clear();
        pull.review.verdict = Verdict::default();
        Ok(())
    }

    /// A pass that starts makes its review run, even if a stop left the review without its stage.
    pub fn review_started(&mut self, origin: &Origin) -> Result<(), Refusal> {
        let Origin::Review { pull } = origin else { return Ok(()) };
        let mut pull = self.pull(pull)?;
        if pull.review.stage != ReviewStage::Running {
            pull.review.stage = ReviewStage::Running;
            self.put(Change::Pull(Box::new(pull)));
        }
        Ok(())
    }

    /// The stage of a review that Claude does not read now. When nothing waits for the user, it is as before its first
    /// comment.
    fn at_rest(&self, pull: &Pull) -> ReviewStage {
        let waits = || self.all_messages(&pull.id).iter().any(|message| message.state.is_waiting());
        if pull.review.is_concluded() || !pull.review.general.trim().is_empty() || waits() {
            return ReviewStage::Ready;
        }
        if pull.review.sent_at.is_some() { ReviewStage::Sent } else { ReviewStage::New }
    }

    /// Puts the stage in line with the comments that the user took out or brought back.
    pub(crate) fn settle_review(&mut self, id: &PullId) -> Result<(), Refusal> {
        let mut pull = self.pull(id)?;
        let stage = self.at_rest(&pull);
        if pull.review.stage != ReviewStage::Running && pull.review.stage != stage {
            pull.review.stage = stage;
            self.put(Change::Pull(Box::new(pull)));
        }
        Ok(())
    }

    /// Claude wrote a point since the start of its last pass.
    fn wrote_point(&self, thread: &ThreadId, drafts: &[ReviewMessage]) -> bool {
        let passes = self.state.turns.values().filter(|turn| &turn.thread == thread);
        let passes = passes.filter(|turn| matches!(turn.origin, Origin::Review { .. }));
        let start = passes.map(|turn| turn.started_at).max();
        drafts.iter().any(|point| point.original.is_some() && start.is_none_or(|start| point.at >= start))
    }

    /// A turn of a review ended. The review ends with its last turn, once no subagent reads for it any more. The user
    /// learns it when Claude wrote a point or came to its conclusion.
    pub fn review_turn_ended(&mut self, thread: &ThreadId, finished: bool) -> Result<(), Refusal> {
        let running = |p: &&Pull| p.review.thread.as_ref() == Some(thread) && p.review.stage == ReviewStage::Running;
        let Some(mut pull) = self.state.pulls.values().find(running).cloned() else { return Ok(()) };
        if self.is_at_work(thread) || finished && self.agents_work(thread) {
            return Ok(());
        }
        self.run(Effect::DropCopy { pull: pull.id.clone() });
        let drafts = self.drafts_of(&pull.id);
        pull.review.stage = self.at_rest(&pull);
        self.put(Change::Pull(Box::new(pull.clone())));
        if pull.review.conclusion.is_none() && !self.wrote_point(thread, &drafts) {
            return Ok(());
        }
        let count = drafts.len() as u32;
        let workspace = self.thread(thread)?.workspace;
        self.ask(workspace, Some(thread.clone()), None, DecisionKind::MessagesReady { pull: pull.id, count });
        Ok(())
    }

    /// Puts a new text of Claude in one of its points. Restore brings back this text from now on.
    pub(crate) fn rewrite(&mut self, point: ReviewMessage, kind: MessageKind, title: String, text: String) {
        let wrote = point.wrote.map(|wrote| Wrote { kind, ..wrote });
        self.put(Change::Message(ReviewMessage { kind, title, original: Some(text.clone()), text, wrote, ..point }));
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
        let owner = self.pull(&pull)?;
        // The window can show the lines from before a push.
        self.finds_lines(&pull);
        self.put(Change::Message(ReviewMessage {
            kept: false,
            id: self.id(),
            pull: pull.clone(),
            anchor,
            kind,
            title: crate::thread::title_from(&text),
            text,
            original: None,
            wrote: None,
            on: Some(commits(&owner)),
            proof: None,
            state: MessageState::Draft,
            at: self.now,
        }));
        self.settle_review(&pull)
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

    pub fn discard(&mut self, id: &MessageId) -> Result<(), Refusal> {
        self.edit_message(id, |message| message.state = MessageState::Discarded)?;
        self.settle_review(&self.message(id)?.pull)
    }

    pub fn recover_message(&mut self, id: &MessageId) -> Result<(), Refusal> {
        let message = self.message(id)?;
        if message.state != MessageState::Discarded {
            return Err(wrong_state("the message is not discarded"));
        }
        let pull = message.pull.clone();
        self.finds_lines(&pull);
        self.put(Change::Message(ReviewMessage { state: MessageState::Draft, ..message }));
        self.settle_review(&pull)
    }

    pub fn delete_message(&mut self, id: &MessageId) -> Result<(), Refusal> {
        let message = self.message(id)?;
        if message.original.is_some() {
            return Err(Refusal::new(RefusalCode::Invalid, "leave a point of Claude out: it stays here"));
        }
        if !message.state.is_editable() && message.state != MessageState::Discarded {
            return Err(wrong_state("the message left already"));
        }
        self.put(Change::MessageGone(message.pull.clone(), message.id));
        self.settle_review(&message.pull)
    }

    /// Sends a message of the review to the thread that corrects the code.
    pub fn fix(&mut self, id: &MessageId, target: FixTarget) -> Result<(), Refusal> {
        let message = self.message(id)?;
        let is_fix = |turn: &&Turn| turn.origin == Origin::Fix { message: id.clone() } && turn.state.is_open();
        if self.state.turns.values().any(|turn| is_fix(&turn)) {
            return Err(wrong_state("Claude corrects this point already"));
        }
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

    /// The user chooses the points of Claude that leave with the review.
    pub fn keep_messages(&mut self, messages: &[MessageId]) -> Result<(), Refusal> {
        for id in messages {
            let message = self.message(id)?;
            if message.state == MessageState::Discarded {
                self.finds_lines(&message.pull);
            }
            let state = match message.state {
                MessageState::Draft | MessageState::Discarded => MessageState::Draft,
                state @ MessageState::Failed { .. } => state,
                _ => return Err(wrong_state("the message left already, or its line is gone")),
            };
            let pull = message.pull.clone();
            self.put(Change::Message(ReviewMessage { state, kept: true, ..message }));
            // A comment that goes after the review left makes a new round.
            self.settle_review(&pull)?;
        }
        Ok(())
    }

    /// The review leaves after a delay, so the user can cancel. A point that the user did not keep stays, and so does a
    /// message whose line left the pull request.
    pub fn hold_review(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        if matches!(pull.review.send, SendState::Held { .. } | SendState::Sending) {
            return Err(wrong_state("the review is leaving already"));
        }
        if pull.mine && pull.review.verdict != Verdict::Comment {
            return Err(wrong_state("the forge refuses this verdict on your own pull request"));
        }
        let ids: Vec<MessageId> =
            self.all_messages(&pull.id).into_iter().filter(ReviewMessage::goes).map(|m| m.id).collect();
        if ids.is_empty() && pull.review.general.trim().is_empty() && pull.review.verdict == Verdict::Comment {
            return Err(Refusal::new(RefusalCode::Invalid, "the review is empty"));
        }
        let at = self.now + Duration::from_secs(self.state.settings.review.hold_secs.into());
        for id in ids {
            self.edit_message(&id, |m| m.state = MessageState::Held { at })?;
        }
        self.run(Effect::Hold { pull: pull.id.clone(), at });
        self.set_send(pull, SendState::Held { at });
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
        let SendState::Held { at } = pull.review.send else { return Ok(()) };
        if at > self.now {
            return Ok(());
        }
        let held = self.held_messages(&pull.id);
        let is_empty = pull.review.general.trim().is_empty() && pull.review.verdict == Verdict::Comment;
        if held.is_empty() && is_empty {
            // The lines of all the messages left the pull request during the delay.
            self.set_send(pull, SendState::Idle);
            return Ok(());
        }
        let messages = held.iter().map(|m| m.id.clone()).collect();
        for message in held {
            self.put(Change::Message(ReviewMessage { state: MessageState::Sending, ..message }));
        }
        self.run(Effect::SendReview { pull: pull.id.clone(), messages });
        self.set_send(pull, SendState::Sending);
        Ok(())
    }

    pub fn messages_sent(&mut self, pull: &PullId, sent: Vec<(MessageId, u64)>) -> Result<(), Refusal> {
        for (id, remote) in sent {
            let message = self.message(&id)?;
            self.put(Change::Message(ReviewMessage { state: MessageState::Sent { at: self.now, remote }, ..message }));
        }
        let mut pull = self.pull(pull)?;
        pull.review.sent_at = Some(self.now);
        if pull.review.send == SendState::Sending {
            pull.review.send = SendState::Idle;
        }
        pull.review.sent_general = std::mem::take(&mut pull.review.general);
        let said = match pull.review.verdict {
            Verdict::Approve => ReviewerState::Approved,
            Verdict::Comment => ReviewerState::Commented,
            Verdict::RequestChanges => ReviewerState::ChangesRequested,
        };
        self.user_said(&mut pull, said, Some(self.now));
        if !self.all_messages(&pull.id).iter().any(ReviewMessage::goes) {
            pull.review.stage = ReviewStage::Sent;
            self.close_notices(&pull.id);
        }
        self.put(Change::Pull(Box::new(pull)));
        Ok(())
    }

    /// The place of the user among the reviewers, until the next read of the forge. The author of a pull request of the
    /// user gives the login.
    fn user_said(&self, pull: &mut Pull, state: ReviewerState, at: Option<Timestamp>) {
        let Some(login) = self.state.pulls.values().find(|one| one.mine).map(|one| one.author.clone()) else { return };
        if pull.mine {
            return;
        }
        let said = Reviewer { login, state, at, old: false };
        match pull.reviewers.iter_mut().find(|one| one.login == said.login) {
            Some(known) => *known = said,
            None => pull.reviewers.push(said),
        }
    }

    pub fn send_failed(&mut self, pull: &PullId, messages: Vec<MessageId>, reason: &str) -> Result<(), Refusal> {
        for id in messages {
            let message = self.message(&id)?;
            if message.state == MessageState::Lost {
                continue;
            }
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
        let remote = match message.state {
            MessageState::Sent { remote, .. } => remote,
            // The second click of a double click comes after the message is back.
            MessageState::Draft => return Ok(()),
            _ => return Err(wrong_state("the message is not sent")),
        };
        self.run(Effect::TakeBack { pull: message.pull, remote });
        Ok(())
    }

    pub fn taken_back(&mut self, pull: &PullId, remotes: &[u64]) -> Result<(), Refusal> {
        for message in self.all_messages(pull) {
            if matches!(message.state, MessageState::Sent { remote, .. } if remotes.contains(&remote)) {
                self.put(Change::Message(ReviewMessage { state: MessageState::Draft, kept: true, ..message }));
            }
        }
        self.finds_lines(pull);
        let mut pull = self.pull(pull)?;
        pull.review.stage = ReviewStage::Ready;
        pull.review.sent_at = None;
        self.user_said(&mut pull, ReviewerState::Asked, None);
        if pull.review.general.trim().is_empty() {
            pull.review.general = std::mem::take(&mut pull.review.sent_general);
        }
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
        // The next read of the forge says if it did the end that was on its way.
        let ending = self.state.pulls.values().filter(|p| p.review.end.is_some());
        for pull in ending.map(|pull| pull.id.clone()).collect::<Vec<_>>() {
            if let Ok(pull) = self.pull(&pull) {
                self.set_end(pull, None);
            }
        }
        let running: Vec<Pull> =
            self.state.pulls.values().filter(|p| p.review.stage == ReviewStage::Running).cloned().collect();
        for running in running {
            let Ok(mut pull) = self.pull(&running.id) else { continue };
            pull.review.stage = self.at_rest(&pull);
            self.put(Change::Pull(Box::new(pull)));
        }
    }

    pub fn ask_reviewer(&mut self, pull: &PullId, login: String) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        let login = login.trim().to_string();
        if login.is_empty() || login.eq_ignore_ascii_case(&pull.author) {
            return Err(Refusal::new(RefusalCode::Invalid, "choose a person who did not write the pull request"));
        }
        if pull.state != PullState::Open {
            return Err(wrong_state("the pull request is merged or closed already"));
        }
        self.run(Effect::AskReviewer { pull: pull.id, login });
        Ok(())
    }

    /// Only a pull request that a link added goes: the forge gives the others again at the next read.
    pub fn unwatch_pull(&mut self, pull: &PullId) -> Result<(), Refusal> {
        let pull = self.pull(pull)?;
        if !pull.is_followed() {
            return Err(wrong_state("the forge gives this pull request, or it has a review here"));
        }
        self.detach_review(&pull.id)?;
        self.close_notices(&pull.id);
        for message in self.all_messages(&pull.id) {
            self.put(Change::MessageGone(pull.id.clone(), message.id));
        }
        self.put(Change::PullGone(pull.id));
        Ok(())
    }

    /// The conversation or the messages of a pull request need its commits: the messages follow their lines.
    fn waits_here(&self, pull: &Pull) -> bool {
        pull.review.thread.is_some() || self.all_messages(&pull.id).iter().any(|message| message.state.is_waiting())
    }

    /// A message that comes into the review can have the line of an older commit.
    pub(crate) fn finds_lines(&mut self, pull: &PullId) {
        self.run(Effect::FetchPull { pull: pull.clone() });
    }

    pub fn anchors_moved(&mut self, moves: Vec<(MessageId, Option<Anchor>)>, on: &(String, String)) {
        for (id, anchor) in moves {
            let Ok(message) = self.message(&id) else { continue };
            if !message.state.is_waiting() {
                continue;
            }
            let message = ReviewMessage { on: Some(on.clone()), ..message };
            let Some(anchor) = anchor else {
                self.put(Change::Message(ReviewMessage { state: MessageState::Lost, ..message }));
                continue;
            };
            let state = match message.state {
                MessageState::Lost => MessageState::Draft,
                MessageState::Failed { .. } if anchor != message.anchor => MessageState::Draft,
                state => state,
            };
            self.put(Change::Message(ReviewMessage { anchor, state, ..message }));
        }
    }

    pub fn pull_seen(
        &mut self,
        pull: Pull,
        notice: Option<PullNotice>,
        workspace: Option<WorkspaceId>,
    ) -> Result<(), Refusal> {
        let old = self.state.pulls.get(&pull.id);
        let mut pull = Pull { review: old.map(|p| p.review.clone()).unwrap_or_default(), ..pull };
        let closed = pull.state != PullState::Open;
        if closed {
            pull.review.end = None;
        }
        // Someone asks for a review again after the user sent one.
        let is_asked_again = old.is_some_and(|old| !old.requested) && pull.requested && !pull.mine;
        if is_asked_again && pull.review.stage == ReviewStage::Sent {
            pull.review.stage = ReviewStage::New;
        }
        if old != Some(&pull) {
            if old.is_some_and(|o| o.head.sha != pull.head.sha) && self.waits_here(&pull) {
                self.finds_lines(&pull.id);
            }
            self.put(Change::Pull(Box::new(pull.clone())));
        }
        if let Some(old) = old.filter(|_| pull.mine) {
            let was_asked = |one: &&Reviewer| old.reviewers.iter().any(|old| old.login == one.login);
            let asked = pull.reviewers.iter().filter(|one| one.state == ReviewerState::Asked && !was_asked(one));
            asked.for_each(|one| self.work_asked(&pull.id, &one.login));
        }
        if pull.state == PullState::Merged && old.is_some_and(|old| old.state == PullState::Open) {
            self.pull_merged(&pull.id)?;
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
