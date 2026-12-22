use crate::*;

mod facts;
mod notice;
mod queue;
mod rewind;

const TITLE_LENGTH: usize = 60;

impl Draft<'_> {
    pub fn create_thread(&mut self, new: NewThread) -> Result<(), Refusal> {
        if self.state.threads.contains_key(&new.id) {
            return Ok(());
        }
        self.workspace(&new.workspace)?;
        let thread = self.new_thread(new);
        self.put(Change::Thread(thread));
        Ok(())
    }

    pub fn new_thread(&self, new: NewThread) -> Thread {
        Thread {
            id: new.id,
            workspace: new.workspace,
            kind: ThreadKind::Work,
            title: String::new(),
            subjects: new.subjects,
            mode: new.mode,
            model: new.model.or_else(|| self.state.settings.claude.model.clone()),
            effort: new.effort.or(self.state.settings.claude.effort),
            status: ThreadStatus::Idle,
            activity: Activity::Quiet,
            session: None,
            cwd: None,
            muted: Vec::new(),
            fill: None,
            launched: 0,
            created_at: self.now,
            updated_at: self.now,
            archived: false,
            branched_from: None,
            draft: None,
            resume_at: None,
            delivered: None,
            remote: Remote::Off,
        }
    }

    pub fn resume_session(
        &mut self,
        workspace: WorkspaceId,
        session: String,
        cwd: std::path::PathBuf,
        title: String,
    ) -> Result<(), Refusal> {
        self.workspace(&workspace)?;
        if self.state.threads.values().any(|t| t.session.as_deref() == Some(&session) && !t.archived) {
            return Err(wrong_state("this session is already open in a thread"));
        }
        let repo =
            self.state.repos.values().filter(|r| cwd.starts_with(&r.path)).max_by_key(|r| r.path.as_os_str().len());
        let thread = self.new_thread(NewThread {
            id: self.id(),
            workspace,
            subjects: repo.map(|r| Subject::Repo { repo: r.id.clone() }).into_iter().collect(),
            mode: self.state.settings.claude.mode,
            model: None,
            effort: None,
        });
        self.put(Change::Thread(Thread { title, session: Some(session), cwd: Some(cwd), ..thread }));
        Ok(())
    }

    pub fn send(&mut self, outgoing: Outgoing) -> Result<(), Refusal> {
        if self.turn(&outgoing.turn).is_ok() {
            return Ok(());
        }
        let thread = self.thread(&outgoing.thread)?;
        if outgoing.text.trim().is_empty() && outgoing.attachments.is_empty() {
            return Err(Refusal::new(RefusalCode::Invalid, "the message is empty"));
        }
        // The message leaves the message box, so its draft goes.
        let thread = Thread { draft: None, ..thread };
        self.start_turn(thread, outgoing.turn, Origin::You, outgoing.text, outgoing.attachments, outgoing.when)
    }

    /// The text of the message box of a thread. The thread keeps its place in the lists.
    pub fn keep_draft(&mut self, thread: &ThreadId, text: String) -> Result<(), Refusal> {
        let thread = self.thread(thread)?;
        let draft = (!text.trim().is_empty()).then_some(protocol::Draft { text, at: self.now });
        if thread.draft.as_ref().map(|old| &old.text) != draft.as_ref().map(|new| &new.text) {
            self.put(Change::Thread(Thread { draft, ..thread }));
        }
        Ok(())
    }

    /// Adds a turn that calls Claude. It waits if another turn runs.
    pub fn start_turn(
        &mut self,
        mut thread: Thread,
        id: TurnId,
        origin: Origin,
        text: String,
        attachments: Vec<Attachment>,
        when: SendWhen,
    ) -> Result<(), Refusal> {
        if thread.title.is_empty() {
            thread.title = title_from(&text);
        }
        let busy = self.running_turn(&thread.id).is_some();
        let turn = Turn {
            id: id.clone(),
            thread: thread.id.clone(),
            index: self.next_index(&thread.id),
            origin,
            text,
            attachments,
            state: if busy { TurnState::Queued } else { TurnState::Running },
            sent: !busy || when == SendWhen::Now,
            started_at: self.now,
            ended_at: None,
            usage: None,
            report: Vec::new(),
            changed: Vec::new(),
            checkpoint: None,
            failure: None,
            reply: None,
        };
        if !busy {
            self.settle_folder(&mut thread);
            self.run(Effect::Checkpoint { thread: thread.id.clone(), turn: id.clone() });
            self.run(Effect::Prompt { thread: thread.id.clone(), turn: id });
            thread.status = ThreadStatus::Working;
            thread.activity = Activity::Thinking;
        } else if when == SendWhen::Now {
            self.run(Effect::Prompt { thread: thread.id.clone(), turn: id });
        }
        thread.updated_at = self.now;
        self.put(Change::Turn(turn));
        self.put(Change::Thread(thread));
        Ok(())
    }

    /// Two threads never write in the same folder. The second one gets a worktree.
    fn settle_folder(&mut self, thread: &mut Thread) {
        if thread.cwd.is_some() {
            return;
        }
        let Some(repo) = thread.repos().next().and_then(|id| self.state.repos.get(id)).cloned() else { return };
        let writes = thread.mode == Mode::Auto && thread.kind == ThreadKind::Work;
        if writes && self.state.holder(&repo, &thread.id).is_some() {
            self.run(Effect::Worktree { thread: thread.id.clone(), repo: repo.id });
        } else {
            thread.cwd = Some(repo.path);
        }
    }

    pub fn stop(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let mut thread = self.thread(id)?;
        let open = self.open_turns(id);
        if open.iter().any(|turn| turn.sent) {
            self.run(Effect::Interrupt { thread: id.clone() });
        }
        for turn in open.into_iter().filter(|turn| turn.state == TurnState::Queued) {
            self.put(Change::Turn(Turn { state: TurnState::Stopped, ended_at: Some(self.now), ..turn }));
        }
        self.expire_permissions(id);
        if self.running_turn(id).is_none() {
            thread.status = ThreadStatus::Idle;
            self.put(Change::Thread(thread));
        }
        Ok(())
    }

    /// The subagents in the background show as stopped at once. Claude Code ends each one after it.
    pub fn stop_agents(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let working = |step: &&Step| {
            &step.thread == id
                && matches!(&step.body, StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.background && !tool.stopped)
        };
        let steps: Vec<Step> = self.state.calls.values().filter(working).cloned().collect();
        if steps.is_empty() {
            return Err(wrong_state("no subagent works in the background"));
        }
        for step in steps {
            if let StepBody::Tool(tool) = &step.body {
                let tool = ToolStep { stopped: true, ..tool.clone() };
                self.put(Change::Step(Step { body: StepBody::Tool(tool), ..step }));
            }
        }
        self.run(Effect::StopAgents { thread: id.clone() });
        Ok(())
    }

    pub fn resume(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        if !matches!(thread.status, ThreadStatus::Interrupted { .. } | ThreadStatus::Failed { .. }) {
            return Err(wrong_state("the thread is not interrupted"));
        }
        let turn = self.id();
        self.start_turn(thread, turn, Origin::You, "Continue.".into(), Vec::new(), SendWhen::Now)
    }

    pub fn archive(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        self.stop(id)?;
        let thread = self.thread(id)?;
        let joined: Vec<PullId> =
            self.state.pulls.values().filter(|p| p.review.joined.as_ref() == Some(id)).map(|p| p.id.clone()).collect();
        for pull in joined {
            let mut pull = self.pull(&pull)?;
            pull.review.joined = None;
            self.put(Change::Pull(Box::new(pull)));
        }
        self.run(Effect::CloseSession { thread: id.clone() });
        self.put(Change::Thread(Thread { archived: true, status: ThreadStatus::Idle, ..thread }));
        Ok(())
    }

    pub fn add_subject(&mut self, id: &ThreadId, subject: Subject) -> Result<(), Refusal> {
        if let Subject::Pull { pull } = &subject {
            return self.join_review(pull, id);
        }
        let mut thread = self.thread(id)?;
        if !thread.subjects.contains(&subject) {
            thread.subjects.push(subject);
            self.run(Effect::Reconfigure { thread: id.clone() });
            self.put(Change::Thread(thread));
        }
        Ok(())
    }

    pub fn remove_subject(&mut self, id: &ThreadId, subject: Subject) -> Result<(), Refusal> {
        if let Subject::Pull { pull } = &subject
            && self.pull(pull)?.review.joined.as_ref() == Some(id)
        {
            return self.detach_review(pull);
        }
        let mut thread = self.thread(id)?;
        thread.subjects.retain(|s| s != &subject);
        self.run(Effect::Reconfigure { thread: id.clone() });
        self.put(Change::Thread(thread));
        Ok(())
    }

    pub fn restore(&mut self, id: &CheckpointId) -> Result<(), Refusal> {
        let checkpoint = self
            .state
            .checkpoints
            .get(id)
            .ok_or_else(|| Refusal::new(RefusalCode::NotFound, "the checkpoint is gone"))?;
        if self.running_turn(&checkpoint.thread).is_some() {
            return Err(wrong_state("stop the turn before you restore the files"));
        }
        self.run(Effect::Restore { checkpoint: id.clone() });
        Ok(())
    }

    /// The block must still be in the changes since the checkpoint. Git checks it, so no state does.
    pub fn revert_block(
        &mut self,
        id: &CheckpointId,
        block: RevertedBlock,
        old_path: Option<String>,
    ) -> Result<(), Refusal> {
        let checkpoint = self
            .state
            .checkpoints
            .get(id)
            .ok_or_else(|| Refusal::new(RefusalCode::NotFound, "the checkpoint is gone"))?;
        let thread = checkpoint.thread.clone();
        if self.running_turn(&thread).is_some() {
            return Err(wrong_state("stop the turn before you change its files"));
        }
        let paths = old_path.into_iter().chain([block.path.clone()]).collect();
        self.run(Effect::RevertBlock { thread, checkpoint: id.clone(), paths, block });
        Ok(())
    }

    /// Adds a turn that only shows an event in the thread.
    pub fn note(&mut self, thread: &ThreadId, origin: Origin) {
        let turn = self.new_turn(thread, origin);
        self.put(Change::Turn(turn));
    }

    /// A finished turn without a message.
    fn new_turn(&self, thread: &ThreadId, origin: Origin) -> Turn {
        Turn {
            id: self.id(),
            thread: thread.clone(),
            index: self.next_index(thread),
            origin,
            text: String::new(),
            attachments: Vec::new(),
            state: TurnState::Done,
            sent: false,
            started_at: self.now,
            ended_at: Some(self.now),
            usage: None,
            report: Vec::new(),
            changed: Vec::new(),
            checkpoint: None,
            failure: None,
            reply: None,
        }
    }

    fn last_turn(&self, thread: &ThreadId) -> Option<Turn> {
        self.state.turns.values().filter(|t| &t.thread == thread).max_by_key(|t| t.index).cloned()
    }

    pub fn fact(&mut self, fact: Fact) -> Result<(), Refusal> {
        match fact {
            Fact::EngineStarted => self.recover(),
            Fact::Agent { thread, fact } => self.agent(&thread, fact)?,
            Fact::Tool { thread, call, caller, tool } => self.tool(&thread, call, caller.as_deref(), tool)?,
            Fact::WorktreeReady { thread, cwd } => {
                let thread = self.thread(&thread)?;
                self.put(Change::Thread(Thread { cwd: Some(cwd), ..thread }));
            }
            Fact::CheckpointMade { checkpoint } => {
                if let Ok(turn) = self.turn(&checkpoint.turn) {
                    self.put(Change::Turn(Turn { checkpoint: Some(checkpoint.id.clone()), ..turn }));
                }
                self.put(Change::Checkpoint(checkpoint));
            }
            Fact::CheckpointPruned { checkpoint } => self.put(Change::CheckpointGone(checkpoint)),
            Fact::Measured { turn, changed } => self.measured(&turn, changed)?,
            Fact::Restored { checkpoint, files, block } => {
                let thread = self.state.checkpoints.get(&checkpoint).map(|c| c.thread.clone());
                if let Some(thread) = thread {
                    self.note(&thread, Origin::Restored { checkpoint, files, block });
                }
            }
            Fact::Summarized { thread, summary } => self.fresh(&thread, summary)?,
            Fact::Rewound { thread, at, dropped, text } => self.rewound(&thread, at, dropped, text)?,
            Fact::Branched { id, thread, turn, at } => self.branched(id, thread, turn, at)?,

            Fact::RepoOpened { workspace, repo } => {
                let mut workspace = self.workspace(&workspace)?;
                let known = self.state.repos.values().find(|r| r.path == repo.path);
                let repo = Repo { id: known.map_or(repo.id, |r| r.id.clone()), ..repo };
                if !workspace.repos.contains(&repo.id) {
                    workspace.repos.push(repo.id.clone());
                    self.put(Change::Workspace(workspace));
                }
                self.source_opened(&repo)?;
                self.put(Change::Repo(repo.clone()));
                self.clone_opened(&repo)?;
            }
            Fact::RepoRead { repo } => self.repo_read(repo)?,
            Fact::ImageKept { workspace, slot, file } => {
                let mut workspace = self.workspace(&workspace)?;
                let old = workspace.look.image_mut(slot).replace(Picture::new(file.clone()));
                self.put(Change::Workspace(workspace));
                if old.is_some_and(|old| old.file != file) {
                    self.run(Effect::SweepImages);
                }
            }
            Fact::CloneFound { repo } => {
                let known = self.state.repos.values().find(|r| r.path == repo.path);
                let repo = Repo { id: known.map_or(repo.id, |r| r.id.clone()), ..repo };
                self.put(Change::Repo(repo.clone()));
                self.clone_opened(&repo)?;
            }
            Fact::PullSeen { pull, notice, workspace } => self.pull_seen(pull, notice, workspace)?,
            Fact::HoldElapsed { pull } => self.hold_elapsed(&pull)?,
            Fact::MessagesSent { pull, sent } => self.messages_sent(&pull, sent)?,
            Fact::SendFailed { pull, messages, reason } => self.send_failed(&pull, messages, &reason)?,
            Fact::TakenBack { pull, remotes } => self.taken_back(&pull, &remotes)?,
            Fact::Shortened { message, text } => {
                let message = self.message(&message)?;
                if message.state.is_editable() {
                    self.put(Change::Message(ReviewMessage { text, ..message }));
                }
            }
            Fact::AnchorsMoved { moves } => self.anchors_moved(moves),

            Fact::MinutePassed => self.study_next()?,
            Fact::StaleFound { workspace, line } => self.stale_found(workspace, line),
            Fact::Conflicted { workspace, thread, repo, path } => {
                self.ask(workspace, thread, None, DecisionKind::Conflict { repo, path });
            }
            Fact::DeliveryMoved { delivery, step, state, detail, failure } => {
                self.delivery_moved(&delivery, step, state, (detail, failure))?;
            }
            Fact::TokenStored { present } => {
                let mut settings = self.state.settings.clone();
                settings.forge.has_token = present;
                self.put(Change::Settings(settings.into()));
                if present {
                    self.run(Effect::PollPulls);
                }
            }
        }
        Ok(())
    }

    /// The engine starts. The processes of the last run are gone.
    fn recover(&mut self) {
        let open: Vec<Turn> = self.state.turns.values().filter(|t| t.state.is_open()).cloned().collect();
        for turn in open {
            let thread = turn.thread.clone();
            self.put(Change::Turn(match turn.state {
                TurnState::Queued => Turn { sent: false, ..turn },
                _ => Turn { state: TurnState::Interrupted, ended_at: Some(self.now), ..turn },
            }));
            if let Ok(thread) = self.thread(&thread) {
                self.put(Change::Thread(Thread {
                    status: ThreadStatus::Interrupted { at: self.now },
                    activity: Activity::Quiet,
                    ..thread
                }));
            }
        }
        let calls: Vec<Step> = self.state.calls.values().cloned().collect();
        for step in calls {
            self.end_call(step, None, ToolState::Failed);
        }
        let threads: Vec<ThreadId> = self.state.threads.keys().cloned().collect();
        for thread in threads {
            self.expire_permissions(&thread);
        }
        let linked: Vec<Thread> = self.state.threads.values().filter(|t| !t.remote.is_off()).cloned().collect();
        for thread in linked {
            self.put(Change::Thread(Thread { remote: Remote::Off, ..thread }));
        }
        self.release_messages();
        self.fail_deliveries();
    }

    fn end_call(&mut self, step: Step, output: Option<Blob>, state: ToolState) {
        if let StepBody::Tool(tool) = &step.body {
            let tool = ToolStep {
                state,
                ended_at: Some(self.now),
                output: output.or_else(|| tool.output.clone()),
                ..tool.clone()
            };
            self.put(Change::Step(Step { body: StepBody::Tool(tool), ..step }));
        }
    }

    fn open_call(&self, thread: &ThreadId, call: &str) -> Option<Step> {
        self.state
            .calls
            .values()
            .find(|s| &s.thread == thread && matches!(&s.body, StepBody::Tool(t) if t.call == call))
            .cloned()
    }

    fn add_step(&mut self, turn: &Turn, body: StepBody) {
        let stored = self.state.next_step.get(&turn.id).copied().unwrap_or(0);
        let index = self.out.changes.iter().fold(stored, |next, change| match change {
            Change::Step(step) if step.turn == turn.id => next.max(step.index + 1),
            _ => next,
        });
        let step =
            Step { id: self.id(), thread: turn.thread.clone(), turn: turn.id.clone(), index, at: self.now, body };
        self.put(Change::Step(step));
    }

    fn end_turn(
        &mut self,
        mut thread: Thread,
        turn: Turn,
        state: TurnState,
        usage: Option<Usage>,
    ) -> Result<(), Refusal> {
        let id = thread.id.clone();
        let finished = state == TurnState::Done;
        // A subagent or a command in the background continues after the turn that started it.
        self.end_calls(&id, |tool| !tool.background && (!finished || tool.parent.is_none()));
        thread.status = match &state {
            TurnState::Failed { reason } => ThreadStatus::Failed { reason: reason.clone() },
            TurnState::Interrupted => ThreadStatus::Interrupted { at: self.now },
            _ => ThreadStatus::Idle,
        };
        thread.activity = Activity::Quiet;
        thread.updated_at = self.now;
        self.put(Change::Turn(Turn { state, usage, ended_at: Some(self.now), ..turn.clone() }));
        self.put(Change::Thread(thread));
        if !finished {
            self.expire_permissions(&id);
        }
        self.run(Effect::Measure { thread: id.clone(), turn: turn.id.clone() });
        if finished {
            self.start_next(&id)?;
        }
        self.review_turn_ended(&id, finished)?;
        self.study_ended(&id)?;
        self.settle_status(&id)?;
        // Without a checkpoint, no file count comes later.
        if turn.checkpoint.is_none() {
            self.tell_end(&turn.id)?;
        }
        Ok(())
    }

    /// Claude reads the message of `next` in the middle of its work. What it does from now on belongs to `next`.
    fn join(&mut self, thread: Thread, running: Option<Turn>, next: Turn) {
        let id = thread.id.clone();
        if let Some(running) = running {
            self.run(Effect::Measure { thread: id.clone(), turn: running.id.clone() });
            self.put(Change::Turn(Turn { state: TurnState::Done, ended_at: Some(self.now), ..running }));
        }
        self.run(Effect::Checkpoint { thread: id, turn: next.id.clone() });
        self.put(Change::Turn(Turn { state: TurnState::Running, sent: true, started_at: self.now, ..next }));
        self.put(Change::Thread(at_work(thread)));
    }

    fn end_calls(&mut self, thread: &ThreadId, which: impl Fn(&ToolStep) -> bool) {
        let ends = |step: &&Step| &step.thread == thread && matches!(&step.body, StepBody::Tool(tool) if which(tool));
        let calls: Vec<Step> = self.state.calls.values().filter(ends).cloned().collect();
        for step in calls {
            self.end_call(step, None, ToolState::Failed);
        }
    }

    /// Starts the oldest turn of the queue. A message that Claude Code has already goes first, and it starts alone.
    pub fn start_next(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let queue = self.open_turns(id);
        let thread = self.thread(id)?;
        if queue.iter().any(|turn| turn.sent) {
            self.put(Change::Thread(at_work(thread)));
            return Ok(());
        }
        let Some(next) = queue.into_iter().next() else { return Ok(()) };
        self.begin(thread, next)
    }

    /// Starts a turn of the queue in a thread where no turn runs.
    fn begin(&mut self, mut thread: Thread, next: Turn) -> Result<(), Refusal> {
        let id = thread.id.clone();
        self.settle_folder(&mut thread);
        self.run(Effect::Checkpoint { thread: id.clone(), turn: next.id.clone() });
        self.run(Effect::Prompt { thread: id, turn: next.id.clone() });
        self.review_started(&next.origin)?;
        self.put(Change::Turn(Turn { state: TurnState::Running, sent: true, started_at: self.now, ..next }));
        self.put(Change::Thread(at_work(thread)));
        Ok(())
    }

    /// Puts the status of the thread in line with its open decisions.
    pub fn settle_status(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        let waits = self.open_decisions(id).iter().any(|d| {
            matches!(
                d.kind,
                DecisionKind::Permission { .. }
                    | DecisionKind::Question { .. }
                    | DecisionKind::Withdraw { .. }
                    | DecisionKind::Rewrite { .. }
            )
        });
        let status = match (&thread.status, waits) {
            (ThreadStatus::Working | ThreadStatus::Idle, true) => ThreadStatus::Waiting,
            (ThreadStatus::Waiting, false) if self.running_turn(id).is_some() => ThreadStatus::Working,
            (ThreadStatus::Waiting, false) => ThreadStatus::Idle,
            _ => return Ok(()),
        };
        self.put(Change::Thread(Thread { status, ..thread }));
        Ok(())
    }

    fn measured(&mut self, id: &TurnId, changed: Vec<FileStat>) -> Result<(), Refusal> {
        let turn = self.turn(id)?;
        let mut report = turn.report.clone();
        let quiet: Vec<String> =
            changed.iter().map(|file| &file.path).filter(|path| !says(&report, path)).cloned().collect();
        if !turn.report.is_empty() && !quiet.is_empty() {
            report.push(ReportItem {
                kind: ReportKind::Unasked,
                title: String::new(),
                detail: String::new(),
                ask: None,
                files: quiet,
                found: true,
                settled: false,
            });
        }
        let files = changed.len() as u32;
        let thread = self.thread(&turn.thread)?;
        if files > 0 && thread.status == ThreadStatus::Idle && thread.kind == ThreadKind::Work {
            self.put(Change::Thread(Thread { activity: Activity::ReadyToShip { files }, ..thread }));
        }
        self.put(Change::Turn(Turn { changed, report, ..turn }));
        self.tell_end(id)
    }

    fn fresh(&mut self, from: &ThreadId, summary: String) -> Result<(), Refusal> {
        let old = self.thread(from)?;
        let new = self.new_thread(NewThread {
            id: self.id(),
            workspace: old.workspace.clone(),
            subjects: old.subjects.clone(),
            mode: old.mode,
            model: old.model.clone(),
            effort: old.effort,
        });
        let new = Thread { title: old.title.clone(), cwd: old.cwd.clone(), muted: old.muted.clone(), ..new };
        self.put(Change::Thread(new.clone()));
        self.put(Change::Thread(Thread { archived: true, ..old.clone() }));
        for pull in old.pulls() {
            let mut pull = self.pull(pull)?;
            if pull.review.joined.as_ref() == Some(from) {
                pull.review.joined = Some(new.id.clone());
                self.put(Change::Pull(Box::new(pull)));
            }
        }
        self.run(Effect::CloseSession { thread: from.clone() });
        let turn = self.id();
        self.start_turn(new, turn, Origin::Fresh { from: from.clone() }, summary, Vec::new(), SendWhen::Now)
    }
}

/// Whether the report names the file, in its list or in its words.
fn says(report: &[ReportItem], path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    report.iter().any(|item| {
        item.files.iter().any(|told| path.ends_with(told.as_str()) || told.ends_with(path))
            || item.title.contains(name)
            || item.detail.contains(name)
    })
}

fn at_work(thread: Thread) -> Thread {
    Thread { status: ThreadStatus::Working, activity: Activity::Thinking, ..thread }
}

/// The first sentence of the first message, short enough for the sidebar.
pub(crate) fn title_from(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let ends = |(at, mark): &(usize, char)| {
        matches!(mark, '.' | '?' | '!') && line[at + mark.len_utf8()..].chars().next().is_none_or(char::is_whitespace)
    };
    let end = line.char_indices().find(ends).map_or(line.len(), |(at, mark)| at + mark.len_utf8());
    let sentence = line[..end].trim_end_matches('.');
    if sentence.chars().count() <= TITLE_LENGTH {
        return sentence.to_string();
    }
    let mut title = String::new();
    for word in sentence.split_whitespace() {
        if title.chars().count() + word.chars().count() + 1 > TITLE_LENGTH {
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    if title.is_empty() { sentence.chars().take(TITLE_LENGTH).collect() } else { title }
}
