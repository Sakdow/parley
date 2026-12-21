//! The function that decides. It receives the state and an input. It returns changes and effects.
//!
//! No input or output, no clock and no random value: the caller gives `now` and the ids. So a test
//! plays a whole scenario in memory, and a fault can be played again from its inputs.

mod decision;
mod delivery;
mod input;
mod maintain;
mod repos;
mod review;
mod state;
mod thread;
pub mod tools;

pub use decision::PLAN_DONE;
pub use input::{AgentFact, Effect, Fact, Input, PullNotice, SessionFacts, ToolReply};
pub use state::State;

use protocol::*;
use std::cell::RefCell;

/// What the engine writes and runs after a decision.
#[derive(Debug, Default)]
pub struct Outcome {
    pub changes: Vec<Change>,
    pub effects: Vec<Effect>,
}

/// The clock and the source of ids of one decision.
pub struct Context<'a> {
    pub now: Timestamp,
    pub ids: &'a mut IdGen,
}

/// The key of an objective that the user wrote starts with this.
const OWN: &str = "own-";

pub type Decided = Result<Outcome, Refusal>;

pub fn decide(state: &State, input: Input, cx: &mut Context) -> Decided {
    let mut draft = Draft { state, out: Outcome::default(), now: cx.now, ids: RefCell::new(cx.ids) };
    match input {
        Input::Command(command) => draft.command(command)?,
        Input::Fact(fact) => draft.fact(fact)?,
    }
    Ok(draft.out)
}

/// The outcome under construction. A rule reads an object through it, so it sees the changes that the
/// rules before it made in the same decision.
pub(crate) struct Draft<'a> {
    pub state: &'a State,
    pub out: Outcome,
    pub now: Timestamp,
    ids: RefCell<&'a mut IdGen>,
}

macro_rules! latest {
    ($self:ident, $variant:ident, $id:expr, $stored:expr) => {
        $self
            .out
            .changes
            .iter()
            .rev()
            .find_map(|change| match change {
                // A large object is in a box.
                Change::$variant(object) if object.id == *$id => Some(std::borrow::Borrow::borrow(object)),
                _ => None,
            })
            .cloned()
            .or_else(|| $stored.get($id).cloned())
    };
}

/// The copies of the images of the user that a look shows.
fn images(look: &WorkspaceLook) -> impl Iterator<Item = &std::path::Path> {
    [&look.emblem_image, &look.band_image].into_iter().flatten().map(|picture| picture.file.as_path())
}

fn missing(what: &str, id: impl std::fmt::Display) -> Refusal {
    Refusal::new(RefusalCode::NotFound, format!("{what} {id} does not exist"))
}

pub(crate) fn wrong_state(detail: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::WrongState, detail)
}

impl Draft<'_> {
    pub fn id<T: Id>(&self) -> T {
        self.ids.borrow_mut().next()
    }

    pub fn put(&mut self, change: Change) {
        self.out.changes.push(change);
    }

    pub fn run(&mut self, effect: Effect) {
        self.out.effects.push(effect);
    }

    pub fn thread(&self, id: &ThreadId) -> Result<Thread, Refusal> {
        latest!(self, Thread, id, self.state.threads).ok_or_else(|| missing("thread", id))
    }

    pub fn pull(&self, id: &PullId) -> Result<Pull, Refusal> {
        latest!(self, Pull, id, self.state.pulls).ok_or_else(|| missing("pull request", id))
    }

    pub fn message(&self, id: &MessageId) -> Result<ReviewMessage, Refusal> {
        latest!(self, Message, id, self.state.messages).ok_or_else(|| missing("message", id))
    }

    pub fn decision(&self, id: &DecisionId) -> Result<Decision, Refusal> {
        latest!(self, Decision, id, self.state.decisions).ok_or_else(|| missing("decision", id))
    }

    pub fn objective(&self, id: &ObjectiveId) -> Result<Objective, Refusal> {
        latest!(self, Objective, id, self.state.objectives).ok_or_else(|| missing("objective", id))
    }

    pub fn fault(&self, id: &FaultId) -> Result<Fault, Refusal> {
        latest!(self, Fault, id, self.state.faults).ok_or_else(|| missing("fault", id))
    }

    /// The settings with the changes of this decision.
    pub fn settings(&self) -> Settings {
        let changed = self.out.changes.iter().rev().find_map(|change| match change {
            Change::Settings(settings) => Some((**settings).clone()),
            _ => None,
        });
        changed.unwrap_or_else(|| self.state.settings.clone())
    }

    pub fn turn(&self, id: &TurnId) -> Result<Turn, Refusal> {
        latest!(self, Turn, id, self.state.turns).ok_or_else(|| missing("turn", id))
    }

    pub fn repo(&self, id: &RepoId) -> Result<Repo, Refusal> {
        latest!(self, Repo, id, self.state.repos).ok_or_else(|| missing("repository", id))
    }

    pub fn workspace(&self, id: &WorkspaceId) -> Result<Workspace, Refusal> {
        latest!(self, Workspace, id, self.state.workspaces).ok_or_else(|| missing("workspace", id))
    }

    /// The turns that are not finished, with the changes of this decision.
    pub fn open_turns(&self, thread: &ThreadId) -> Vec<Turn> {
        let mut ids: Vec<TurnId> =
            self.state.turns.values().filter(|t| &t.thread == thread).map(|t| t.id.clone()).collect();
        for change in &self.out.changes {
            if let Change::Turn(turn) = change
                && &turn.thread == thread
                && !ids.contains(&turn.id)
            {
                ids.push(turn.id.clone());
            }
        }
        let mut turns: Vec<Turn> =
            ids.iter().filter_map(|id| self.turn(id).ok()).filter(|t| t.state.is_open()).collect();
        turns.sort_by_key(|t| t.index);
        turns
    }

    pub fn running_turn(&self, thread: &ThreadId) -> Option<Turn> {
        self.open_turns(thread).into_iter().find(|t| t.state == TurnState::Running)
    }

    pub fn next_index(&self, thread: &ThreadId) -> u32 {
        let stored = self.state.next_turn.get(thread).copied().unwrap_or(0);
        self.out.changes.iter().fold(stored, |next, change| match change {
            Change::Turn(turn) if &turn.thread == thread => next.max(turn.index + 1),
            _ => next,
        })
    }

    /// The open decisions of a thread, with the changes of this decision.
    pub fn open_decisions(&self, thread: &ThreadId) -> Vec<Decision> {
        let mut ids: Vec<DecisionId> =
            self.state.decisions.values().filter(|d| d.thread.as_ref() == Some(thread)).map(|d| d.id.clone()).collect();
        for change in &self.out.changes {
            if let Change::Decision(decision) = change
                && decision.thread.as_ref() == Some(thread)
                && !ids.contains(&decision.id)
            {
                ids.push(decision.id.clone());
            }
        }
        ids.iter().filter_map(|id| self.decision(id).ok()).filter(Decision::is_open).collect()
    }

    #[expect(clippy::too_many_lines, reason = "one arm for each command")]
    fn command(&mut self, command: Command) -> Result<(), Refusal> {
        use Command::*;
        match command {
            CreateWorkspace { name, roots } => {
                let id = self.id();
                let look = WorkspaceLook::default();
                self.put(Change::Workspace(Workspace { id, name, repos: Vec::new(), opened_at: self.now, look }));
                if !roots.is_empty() {
                    let mut settings = self.state.settings.clone();
                    settings.roots.extend(roots.into_iter().filter(|r| !self.state.settings.roots.contains(r)));
                    self.put(Change::Settings(settings.into()));
                }
            }
            RenameWorkspace { workspace, name } => {
                let workspace = self.workspace(&workspace)?;
                self.put(Change::Workspace(Workspace { name, ..workspace }));
            }
            SetWorkspaceLook { workspace, look } => {
                let workspace = self.workspace(&workspace)?;
                let dropped = images(&workspace.look).any(|file| !images(&look).any(|kept| kept == file));
                self.put(Change::Workspace(Workspace { look, ..workspace }));
                if dropped {
                    self.run(Effect::SweepImages);
                }
            }
            SetWorkspaceImage { workspace, slot, source } => {
                self.workspace(&workspace)?;
                self.run(Effect::KeepImage { workspace, slot, source });
            }
            AddRepo { workspace, path } => {
                self.workspace(&workspace)?;
                self.run(Effect::OpenRepo { workspace, path });
            }
            RemoveRepo { workspace, repo } => {
                let mut workspace = self.workspace(&workspace)?;
                workspace.repos.retain(|r| r != &repo);
                self.put(Change::Workspace(workspace));
            }
            MoveRepo { repo, path } => {
                let repo = self.repo(&repo)?;
                if repo.path != path {
                    self.run(Effect::MoveRepo { repo: repo.id, path });
                }
            }
            RemoveWorkspace { workspace } => {
                self.workspace(&workspace)?;
                let threads: Vec<_> =
                    self.state.threads.values().filter(|t| t.workspace == workspace).map(|t| t.id.clone()).collect();
                for thread in threads {
                    self.run(Effect::CloseSession { thread: thread.clone() });
                    self.put(Change::ThreadGone(thread));
                }
                let shown = self.workspace(&workspace).is_ok_and(|known| images(&known.look).next().is_some());
                self.put(Change::WorkspaceGone(workspace));
                if shown {
                    self.run(Effect::SweepImages);
                }
            }
            UpdateSettings(settings) => {
                let settings = settings.bounded();
                let has_token = self.state.settings.forge.has_token;
                let forge_changed = settings.forge.url != self.state.settings.forge.url;
                let maintainer = self.maintainer_settings(settings.maintainer.as_ref());
                let forge = Forge { has_token, ..settings.forge };
                self.put(Change::Settings(Settings { forge, maintainer, ..settings }.into()));
                self.study_next()?;
                if forge_changed {
                    self.run(Effect::PollPulls);
                }
            }
            SetForgeToken { token } => self.run(Effect::StoreToken { token }),

            CreateThread(new) => self.create_thread(new)?,
            ResumeSession { workspace, session, cwd, title } => self.resume_session(workspace, session, cwd, title)?,
            Send(outgoing) => self.send(outgoing)?,
            Queued { turn, action } => self.change_queued(&turn, action)?,
            Stop { thread } => self.stop(&thread)?,
            Resume { thread } => self.resume(&thread)?,
            Rename { thread, title } => {
                let thread = self.thread(&thread)?;
                self.put(Change::Thread(Thread { title, ..thread }));
            }
            Command::Draft { thread, text } => self.keep_draft(&thread, text)?,
            Archive { thread } => self.archive(&thread)?,
            AddSubject { thread, subject } => self.add_subject(&thread, subject)?,
            RemoveSubject { thread, subject } => self.remove_subject(&thread, subject)?,
            SetMode { thread, mode } => {
                let thread = self.thread(&thread)?;
                self.run(Effect::SetMode { thread: thread.id.clone(), mode });
                self.put(Change::Thread(Thread { mode, ..thread }));
            }
            SetModel { thread, model } => {
                let thread = self.thread(&thread)?;
                self.run(Effect::SetModel { thread: thread.id.clone(), model: model.clone() });
                self.put(Change::Thread(Thread { model, ..thread }));
            }
            SetEffort { thread, effort } => {
                let thread = self.thread(&thread)?;
                if thread.effort != effort {
                    self.run(Effect::Reconfigure { thread: thread.id.clone() });
                    self.put(Change::Thread(Thread { effort, ..thread }));
                }
            }
            MuteServer { thread, server, muted } => {
                let mut thread = self.thread(&thread)?;
                thread.muted.retain(|s| s != &server);
                if muted {
                    thread.muted.push(server);
                }
                self.run(Effect::Reconfigure { thread: thread.id.clone() });
                self.put(Change::Thread(thread));
            }
            Reload { thread } => self.run(Effect::Reconfigure { thread: self.thread(&thread)?.id }),
            StartFresh { thread } => {
                let thread = self.thread(&thread)?;
                if thread.session.is_none() {
                    return Err(wrong_state("the thread has no session to summarize"));
                }
                if self.running_turn(&thread.id).is_some() {
                    return Err(wrong_state("wait for the end of the turn"));
                }
                self.run(Effect::Summarize { thread: thread.id });
            }
            Decide { decision, answer } => self.decide(&decision, answer)?,
            SettleReport { turn, item } => {
                let mut turn = self.turn(&turn)?;
                let line = turn.report.get_mut(item as usize).ok_or_else(|| missing("report line", item))?;
                line.settled = true;
                self.put(Change::Turn(turn));
            }
            Restore { checkpoint } => self.restore(&checkpoint)?,
            RevertBlock { checkpoint, block, old_path } => self.revert_block(&checkpoint, block, old_path)?,
            Rewind { thread, turn, files, text } => self.rewind(thread, turn, files, text)?,
            Branch { id, thread, turn } => self.branch(id, thread, turn)?,

            WatchPull { url } => self.run(Effect::FindPull { url }),
            LaunchReview(launch) => self.launch_review(launch)?,
            JoinReview { pull, thread } => self.join_review(&pull, &thread)?,
            DetachReview { pull } => self.detach_review(&pull)?,
            TreatPull { pull, workspace } => self.treat_pull(&pull, workspace)?,
            EditReview { pull, general, verdict } => {
                let mut pull = self.pull(&pull)?;
                pull.review.general = general.unwrap_or(pull.review.general);
                pull.review.verdict = verdict.unwrap_or(pull.review.verdict);
                self.put(Change::Pull(Box::new(pull)));
            }
            MarkRead { pull, path, read } => {
                let mut pull = self.pull(&pull)?;
                pull.review.read.retain(|p| p != &path);
                if read {
                    pull.review.read.push(path);
                }
                self.put(Change::Pull(Box::new(pull)));
            }
            IgnoreName { pull, name } => {
                let mut pull = self.pull(&pull)?;
                if !pull.review.ignored_names.contains(&name) {
                    pull.review.ignored_names.push(name);
                }
                self.put(Change::Pull(Box::new(pull)));
            }
            AddMessage { pull, anchor, kind, text } => self.add_own_message(pull, anchor, kind, text)?,
            EditMessage { message, text, kind } => self.edit_message(&message, |m| {
                m.text = text.unwrap_or_else(|| std::mem::take(&mut m.text));
                m.kind = kind.unwrap_or(m.kind);
            })?,
            ResetMessage { message } => self.edit_message(&message, |m| {
                if let Some(original) = &m.original {
                    m.text = original.clone();
                }
            })?,
            Include { message } => self.edit_message(&message, |m| m.aside = false)?,
            Discard { message } => self.edit_message(&message, |m| m.state = MessageState::Discarded)?,
            Recover { message } => {
                let message = self.message(&message)?;
                if message.state != MessageState::Discarded {
                    return Err(wrong_state("the message is not discarded"));
                }
                self.put(Change::Message(ReviewMessage { state: MessageState::Draft, ..message }));
            }
            Shorten { message } => {
                let message = self.message(&message)?;
                if !message.state.is_editable() {
                    return Err(wrong_state("the message left already"));
                }
                self.run(Effect::Shorten { message: message.id });
            }
            Fix { message, thread } => self.fix(&message, thread)?,
            SendMessages { pull, messages, whole } => self.hold_messages(&pull, messages, whole)?,
            CancelSend { pull } => self.cancel_send(&pull)?,
            TakeBack { message } => self.take_back(&message)?,
            AnswerTalk { pull, place, text } => {
                let pull = self.pull(&pull)?;
                if text.trim().is_empty() {
                    return Err(Refusal::new(RefusalCode::Invalid, "write the answer"));
                }
                self.run(Effect::AnswerTalk { pull: pull.id, place, text: text.trim().into() });
            }
            SaveObjective { key, title, detail } => {
                if title.trim().is_empty() {
                    return Err(Refusal::new(RefusalCode::Invalid, "write the sentence to check"));
                }
                let key = key.unwrap_or_else(|| format!("{OWN}{}", self.id::<ObjectiveId>()));
                let builtin = !key.starts_with(OWN);
                let template =
                    ObjectiveTemplate { key: key.clone(), title, detail, builtin, changed: builtin, uses: 0 };
                self.put(Change::Template(key, template));
            }
            ForgetObjective { key } => self.put(Change::TemplateGone(key)),

            Deliver(plan) => self.deliver(plan)?,

            LinkMaintainer { workspace, source } => self.link_maintainer(workspace, source)?,
            UnlinkMaintainer => self.unlink_maintainer()?,
            ReportFault(report) => self.fault_seen(report)?,
            StudyFault { fault } => self.study(&fault)?,
            FixFault { fault, thread } => self.fix_fault(&fault, thread)?,
            IgnoreFault { fault, ignored } => self.ignore_fault(&fault, ignored)?,
            ClassifyFault { fault, app } => self.classify_fault(&fault, app)?,
            MarkFaultFixed { fault, fixed } => self.mark_fixed(&fault, fixed)?,

            WriteFile { .. }
            | EditFile { .. }
            | ApplyEdits { .. }
            | CreateFolder { .. }
            | MoveEntry { .. }
            | RemoveEntry { .. }
            | SavePrompt { .. }
            | ResetPrompt { .. }
            | CheckClaude
            | CheckSetup
            | CheckUpdate
            | SetIdentity { .. }
            | OpenTerminal { .. }
            | TypeTerminal { .. }
            | ResizeTerminal { .. }
            | ScrollTerminal { .. }
            | CloseTerminal { .. }
            | RunTest { .. }
            | InstallLanguage { .. }
            | FixChecks { .. }
            | Debug { .. } => {
                return Err(Refusal::new(RefusalCode::Invalid, "this command does not change the state"));
            }
        }
        Ok(())
    }
}
