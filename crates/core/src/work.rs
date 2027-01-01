//! The work of Claude on a ticket, step by step. Each step starts with a message of the app, and ends when Claude calls
//! `finish_step`. The step after it starts alone, except where the user reads the result first.

mod again;
mod plan;

use crate::{
    ticket::Moment,
    tools::{FinishStep, RunGiven},
    *,
};
use plan::{arranged, choose};

const CUT: &str = "The app stopped before the pull requests opened. Run the step again to send the change";

impl Draft<'_> {
    pub fn work(&self, id: &WorkId) -> Result<Work, Refusal> {
        latest!(self, Work, id, self.state.works).ok_or_else(|| missing("work", id))
    }

    pub(crate) fn work_of(&self, thread: &ThreadId) -> Option<Work> {
        self.work(&self.thread(thread).ok()?.work?).ok()
    }

    /// Claude stopped before the end of a step, and nothing runs.
    pub(crate) fn work_stopped(&self, thread: &ThreadId) -> bool {
        let work = self.work_of(thread).filter(|_| self.open_turns(thread).is_empty());
        work.is_some_and(|work| work.steps.iter().any(|step| step.state == StepState::Stopped))
    }

    fn keep_work(&mut self, work: Work) {
        self.put(Change::Work(Box::new(work)));
    }

    pub fn work_command(&mut self, command: Command) -> Result<(), Refusal> {
        match command {
            Command::StartWork(start) => {
                let ticket = start.ticket.clone();
                self.start_work(*start)?;
                self.follow_work(&ticket, Moment::Start)
            }
            Command::AskStep { step, message } => self.ask_step(&step, message),
            Command::GoOn { work, note } => self.go_on(&work, note),
            Command::RedoStep { work, step, note } => self.redo_step(&work, &step, &note),
            Command::PauseWork { work, on } => self.pause_work(&work, on),
            Command::PlanSteps { work, steps } => self.plan_steps(&work, steps),
            Command::EndWork { work } => self.end_work(&work),
            _ => Err(wrong_state("this command does not belong to a work")),
        }
    }

    /// A work that starts without the user does not move its ticket. The first go-on of the user does.
    pub(crate) fn start_work(&mut self, start: WorkStart) -> Result<(), Refusal> {
        if self.state.works.contains_key(&start.id) {
            return Ok(());
        }
        let ticket = self.ticket(&start.ticket)?;
        self.workspace(&start.workspace)?;
        if self.state.works.values().any(|work| work.ticket == ticket.id && !work.is_done()) {
            return Err(wrong_state("Claude already works on this ticket"));
        }
        if start.steps.is_empty() {
            return Err(Refusal::new(RefusalCode::Invalid, "add a step before the start"));
        }
        let thread = self.new_thread(NewThread {
            id: self.id(),
            workspace: start.workspace.clone(),
            subjects: start.repos.into_iter().map(|repo| Subject::Repo { repo }).collect(),
            mode: Mode::Auto,
            model: None,
            effort: None,
        });
        let title = format!("{} {}", ticket.key, ticket.title);
        self.put(Change::Thread(Thread { title, named: true, work: Some(start.id.clone()), ..thread.clone() }));
        if ticket.later {
            self.put(Change::Ticket(Box::new(Ticket { later: false, ..ticket.clone() })));
        }
        let note = start.note.trim().to_string();
        let work = Work {
            id: start.id,
            workspace: start.workspace,
            ticket: ticket.id,
            thread: thread.id,
            note: note.clone(),
            steps: arranged(&[], start.steps),
            paused: false,
            model: None,
            effort: None,
            then: None,
            started_at: self.now,
            archived: false,
            ended_at: None,
            log: Vec::new(),
        };
        self.advance(work, note)
    }

    /// The message starts the step. Its text has only the words of the user: the engine writes the rest.
    fn start_step(&mut self, work: Work, key: &str, note: String) -> Result<(), Refusal> {
        let id = self.id();
        self.start_step_as(id, work, key, note)
    }

    fn start_step_as(&mut self, id: TurnId, mut work: Work, key: &str, note: String) -> Result<(), Refusal> {
        let mut thread = self.thread(&work.thread)?;
        let step = work.steps.iter_mut().find(|step| step.key == key).ok_or_else(|| missing("step", key))?;
        let (said, attached): (Vec<String>, Vec<_>) =
            std::mem::take(&mut step.notes).into_iter().map(|note| (note.text, note.attachments)).unzip();
        let said = said.into_iter().chain([note]).filter(|text| !text.is_empty());
        let (note, attachments) = (said.collect::<Vec<_>>().join("\n\n"), attached.concat());
        step.state = StepState::Running;
        step.runs += 1;
        step.turns.push(id.clone());
        step.before = step.result.take().or(step.before.take());
        (step.started_at, step.ended_at) = (Some(self.now), None);
        let step = step.model.clone();
        self.lead_as(&mut thread, &work, &step);
        (work.ended_at, work.then) = (None, None);
        self.keep_work(work);
        self.start_turn(thread, id.clone(), Origin::You, note, attachments, SendWhen::AfterTurn)?;
        let turn = self.turn(&id)?;
        self.put(Change::Turn(Turn { step: Some(key.into()), ..turn }));
        Ok(())
    }

    /// The conversation takes the model of a step that the leader does itself, or the one that the user chose in the
    /// message box, or the one of its leader.
    fn lead_as(&mut self, thread: &mut Thread, work: &Work, step: &StepModel) {
        let settings = self.settings();
        let lead = settings.crew.profile(LEAD).unwrap_or_default();
        let own = Some(step).filter(|step| step.profile == LEAD);
        let model =
            own.and_then(|step| step.model.clone()).or(work.model.clone()).or(lead.model).or(settings.claude.model);
        let effort = own.and_then(|step| step.effort).or(work.effort).or(lead.effort).or(settings.claude.effort);
        if (&thread.model, thread.effort) != (&model, effort) {
            (thread.model, thread.effort) = (model, effort);
            if thread.session.is_some() {
                self.run(Effect::Reconfigure { thread: thread.id.clone() });
            }
        }
    }

    /// The user chose the model in the message box. The next steps keep it.
    pub(crate) fn keep_model(&mut self, thread: &ThreadId, model: Option<String>) {
        if let Some(work) = self.work_of(thread).filter(|work| work.model != model) {
            self.keep_work(Work { model, ..work });
        }
    }

    pub(crate) fn keep_effort(&mut self, thread: &ThreadId, effort: Option<Effort>) {
        if let Some(work) = self.work_of(thread).filter(|work| work.effort != effort) {
            self.keep_work(Work { effort, ..work });
        }
    }

    /// Starts the first step that has to run. A step that waits for the user holds the ones after it. The work ends when
    /// all its steps are over.
    fn advance(&mut self, mut work: Work, note: String) -> Result<(), Refusal> {
        match work.steps.iter().find(|step| step.state != StepState::Done).map(|step| (step.key.clone(), step.state)) {
            None => work.ended_at = Some(self.now),
            Some((key, StepState::Waiting | StepState::Stale)) if !work.paused => {
                return self.start_step(work, &key, note);
            }
            Some(_) => {}
        }
        self.keep_work(work);
        Ok(())
    }

    /// A turn that no step started goes to the step where the work is. A step that waited for the user runs again.
    pub(crate) fn turn_joins_step(&mut self, thread: &ThreadId, turn: &TurnId) {
        let Some(mut work) = self.work_of(thread) else { return };
        let (is_over, at) = (work.is_done(), work.at().map(|step| step.key.clone()));
        let asked = work.step_of(turn).map(|step| step.key.clone());
        let is_new = asked.is_none();
        let Some(step) = work.steps.iter_mut().find(|step| Some(&step.key) == asked.as_ref().or(at.as_ref())) else {
            return;
        };
        let wakes = !is_over && matches!(step.state, StepState::Asks | StepState::Stopped);
        if is_new {
            step.turns.push(turn.clone());
        }
        if wakes {
            step.state = StepState::Running;
        }
        if is_new || wakes {
            self.keep_work(work);
        }
    }

    /// The message goes to the part of the conversation of this step. A step that did not start keeps it for its start,
    /// except when the work is over: no start reads it.
    fn ask_step(&mut self, key: &str, message: Outgoing) -> Result<(), Refusal> {
        if self.is_unread_step(&message.thread, key) && self.start_with(&message)? {
            return Ok(());
        }
        let mut work = self.work_of(&message.thread).ok_or_else(|| missing("work of the thread", &message.thread))?;
        let is_over = work.is_done();
        let step = work.steps.iter_mut().find(|step| step.key == key).ok_or_else(|| missing("step", key))?;
        if step.runs == 0 && !is_over {
            let note = StepNote { text: message.text.trim().into(), attachments: message.attachments };
            // A message leaves again if the engine stopped before its answer.
            if step.notes.last() != Some(&note) {
                step.notes.push(note);
            }
            self.keep_work(work);
            return Ok(());
        }
        if step.runs > 0 && !step.turns.contains(&message.turn) {
            step.turns.push(message.turn.clone());
            self.keep_work(work);
        }
        self.send(message)
    }

    /// The last open turn of the conversation ended. Without a result, the step stopped before its end.
    pub fn work_turn_ended(&mut self, thread: &ThreadId, finished: bool) -> Result<(), Refusal> {
        let Some(mut work) = self.work_of(thread) else { return Ok(()) };
        if self.is_at_work(thread) {
            return Ok(());
        }
        if let Some(next) = work.then.take() {
            return self.start_step(work, &next.step, next.note);
        }
        let Some(step) = work.running() else { return Ok(()) };
        let (key, has_result) = (step.key.clone(), step.result.is_some());
        if finished && has_result {
            return self.conclude(work, &key);
        }
        // Claude waits for its agents. It starts again when one of them ends.
        if finished && self.agents_work(thread) {
            return Ok(());
        }
        self.tell(&mut work, &key, false);
        self.settle(&mut work, &key, if has_result { StepState::Asks } else { StepState::Stopped });
        self.keep_work(work);
        Ok(())
    }

    /// Writes in the log of the work what the step gave. A question about a result does not write it again.
    fn tell(&self, work: &mut Work, key: &str, back: bool) {
        let Some(step) = work.step(key) else { return };
        let last = work.log.iter().rev().find(|one| one.step == key && one.turn.is_some());
        let given = step.result.as_ref().map(|result| result.at);
        if step.model.gives != Gives::Pulls && last.is_some_and(|last| given.is_some_and(|at| at <= last.at)) {
            return;
        }
        let event = |did| WorkEvent {
            at: self.now,
            step: key.into(),
            turn: step.turns.last().cloned(),
            secs: step.started_at.map_or(0, |at| u32::try_from(self.now.since(at).as_secs()).unwrap_or(u32::MAX)),
            did,
        };
        let is_known =
            |did: &StepDid| matches!(did, StepDid::Opened { .. }) && work.log.iter().any(|one| one.did == *did);
        let did = StepDid::of(step, back).into_iter().filter(|did| !is_known(did));
        let did = did.map(|did| match did {
            StepDid::Chose { .. } => {
                let left = work.steps.iter().filter(|step| step.state == StepState::Waiting).count();
                StepDid::Chose { steps: u32::try_from(left).unwrap_or(u32::MAX) }
            }
            did => did,
        });
        let events: Vec<WorkEvent> = did.map(event).collect();
        work.log.extend(events);
    }

    /// The forge has a request of the user on a pull request of a work.
    pub(crate) fn work_asked(&mut self, pull: &PullId, login: &str) {
        for mut work in self.works_with(pull) {
            let did = StepDid::Asked { pull: pull.clone(), login: login.into() };
            self.tell_of_pull(&mut work, pull, did);
            self.keep_work(work);
        }
    }

    /// The forge merged a pull request of a work. The step that waited for the user is over with the last one.
    pub(crate) fn work_merged(&mut self, pull: &PullId) -> Result<(), Refusal> {
        for mut work in self.works_with(pull) {
            self.tell_of_pull(&mut work, pull, StepDid::Merged { pull: pull.clone() });
            let is_open = |pull: &PullId| self.pull(pull).is_ok_and(|pull| pull.state == PullState::Open);
            let waits = |step: &&WorkStep| {
                step.state == StepState::Asks
                    && step.result.as_ref().is_some_and(|result| {
                        result.pulls.contains(pull) && !result.pulls.iter().any(is_open) && !result.is_wrong()
                    })
            };
            match work.steps.iter().find(waits).map(|step| step.key.clone()) {
                Some(key) => {
                    self.settle(&mut work, &key, StepState::Done);
                    self.advance(work, String::new())?;
                }
                None => self.keep_work(work),
            }
        }
        Ok(())
    }

    fn works_with(&self, pull: &PullId) -> Vec<Work> {
        let works = self.state.works.keys().filter_map(|id| self.work(id).ok());
        works.filter(|work| work.step_with_pull(pull).is_some()).collect()
    }

    fn tell_of_pull(&self, work: &mut Work, pull: &PullId, did: StepDid) {
        let Some(step) = work.step_with_pull(pull).map(|step| step.key.clone()) else { return };
        if work.log.iter().all(|one| one.did != did) {
            work.log.push(WorkEvent { at: self.now, step, turn: None, secs: 0, did });
        }
    }

    pub(crate) fn agents_work(&self, thread: &ThreadId) -> bool {
        self.state.calls.values().any(|step| {
            &step.thread == thread
                && matches!(&step.body, StepBody::Tool(tool) if tool.verb == ToolVerb::Agent && tool.background && !tool.stopped)
        })
    }

    fn settle(&self, work: &mut Work, key: &str, state: StepState) {
        if let Some(step) = work.steps.iter_mut().find(|step| step.key == key) {
            (step.state, step.ended_at) = (state, Some(self.now));
        }
    }

    /// The step has its result. A problem sends the work back, a stop asks the user, else the next step starts.
    fn conclude(&mut self, mut work: Work, key: &str) -> Result<(), Refusal> {
        let Some(step) = work.step(key) else { return Ok(()) };
        let result = step.result.clone().unwrap_or_default();
        if !result.drafts.is_empty() {
            let is_leaving = |delivery: &Delivery| delivery.thread == work.thread && delivery.is_sending();
            if !self.state.deliveries.values().any(is_leaving) {
                self.run(Effect::Ship { thread: work.thread, work: work.id });
            }
            return Ok(());
        }
        let wrong = result.is_wrong();
        if wrong
            && step.runs < step.runs_at_most()
            && let Some(back) = step.back.clone().filter(|back| work.step(back).is_some())
        {
            self.tell(&mut work, key, true);
            work.make_stale_after(&back);
            send_back(&mut work, &back, Some(key.into()));
            return self.start_step(work, &back, String::new());
        }
        let asks = wrong || step.model.stop;
        self.tell(&mut work, key, false);
        send_back(&mut work, key, None);
        self.settle(&mut work, key, if asks { StepState::Asks } else { StepState::Done });
        if asks {
            self.keep_work(work);
            return Ok(());
        }
        self.advance(work, String::new())
    }

    fn go_on(&mut self, id: &WorkId, note: String) -> Result<(), Refusal> {
        let mut work = self.work(id)?;
        if work.is_done() {
            return Err(wrong_state("the work is over. Reopen it first"));
        }
        let waits = |step: &&WorkStep| matches!(step.state, StepState::Asks | StepState::Stopped);
        let Some(key) = work.steps.iter().find(waits).map(|step| step.key.clone()) else {
            return Err(wrong_state("no step waits for you"));
        };
        work.paused = false;
        self.follow_work(&work.ticket, Moment::Start)?;
        // The pull requests leave first, then the next step has the note.
        if work.step(&key).is_some_and(WorkStep::leaves) {
            let text = note.trim().to_string();
            for step in &mut work.steps {
                if step.key == key {
                    step.state = StepState::Running;
                }
            }
            let next = work.steps.iter_mut().find(|step| matches!(step.state, StepState::Waiting | StepState::Stale));
            if let Some(next) = next.filter(|_| !text.is_empty()) {
                next.notes.push(StepNote { text, attachments: Vec::new() });
            }
            self.keep_work(work.clone());
            return self.conclude(work, &key);
        }
        self.settle(&mut work, &key, StepState::Done);
        self.advance(work, note.trim().into())
    }

    fn pause_work(&mut self, id: &WorkId, on: bool) -> Result<(), Refusal> {
        let work = self.work(id)?;
        if work.is_done() && (on || !work.is_left()) {
            return Err(wrong_state("the work is over"));
        }
        let work = Work { paused: on, ended_at: None, ..work };
        let waits = work.steps.iter().any(|step| matches!(step.state, StepState::Asks | StepState::Stopped));
        if on || waits || work.running().is_some() {
            self.keep_work(work);
            return Ok(());
        }
        self.advance(work, String::new())
    }

    fn end_work(&mut self, id: &WorkId) -> Result<(), Refusal> {
        let mut work = self.work(id)?;
        for step in &mut work.steps {
            if step.state == StepState::Running {
                step.state = StepState::Stopped;
            }
        }
        let thread = work.thread.clone();
        self.keep_work(Work { ended_at: Some(self.now), then: None, ..work });
        if self.agents_work(&thread) {
            self.stop_agents(&thread, None)?;
        }
        // A thread that failed stays at rest too, or a sign-in starts it again.
        let is_cut =
            matches!(self.thread(&thread)?.status, ThreadStatus::Failed { .. } | ThreadStatus::Interrupted { .. });
        if self.open_turns(&thread).is_empty() && !is_cut { Ok(()) } else { self.stop(&thread) }
    }

    /// The engine stopped in the middle of these steps.
    pub fn stop_works(&mut self) {
        let is_open = |work: &&Work| work.then.is_some() || work.running().is_some();
        let open: Vec<Work> = self.state.works.values().filter(is_open).cloned().collect();
        for mut work in open {
            self.hold_next(&mut work);
            if let Some(step) = work.steps.iter_mut().find(|step| step.state == StepState::Running) {
                let (key, has_result) = (step.key.clone(), step.result.is_some());
                if step.leaves() {
                    hold(step, CUT.into());
                }
                self.settle(&mut work, &key, if has_result { StepState::Asks } else { StepState::Stopped });
            }
            self.keep_work(work);
        }
    }

    /// Claude gives the result of a step. The end of its turn starts the next one.
    pub(crate) fn finish_step(&mut self, thread: &ThreadId, input: FinishStep) -> Result<String, Refusal> {
        let invalid = |detail: String| Refusal::new(RefusalCode::Invalid, detail);
        let mut work = self.work_of(thread).ok_or_else(|| invalid("this conversation has no steps".into()))?;
        let key = input.step.trim().to_string();
        let Some(step) = work.steps.iter_mut().find(|step| step.key == key && step.runs > 0) else {
            let known: Vec<String> =
                work.steps.iter().filter(|step| step.runs > 0).map(|step| format!("`{}`", step.key)).collect();
            return Err(invalid(format!("no step has this name. The steps are {}", known.join(", "))));
        };
        if input.summary.trim().is_empty() {
            return Err(invalid("say in one line what the step gives, in `summary`".into()));
        }
        let gives = step.model.gives;
        if gives == Gives::Pulls && input.pulls.is_empty() {
            return Err(invalid("give the title and the description of each pull request, in `pulls`".into()));
        }
        if gives == Gives::Steps && input.steps.is_empty() {
            return Err(invalid("choose the next steps, in `steps`".into()));
        }
        let runs = if gives == Gives::Tests { self.runs_of(step, input.runs, &input.tests) } else { Vec::new() };
        let pulls = step.shown().map(|before| before.pulls.clone()).unwrap_or_default();
        step.result = Some(StepResult {
            summary: input.summary.trim().into(),
            text: input.text.trim().into(),
            problems: input.problems,
            tests: input.tests,
            runs,
            command: input.command.trim().into(),
            criteria: input.criteria.into_iter().filter(|one| !one.trim().is_empty()).collect(),
            drafts: if gives == Gives::Pulls { input.pulls } else { Vec::new() },
            pulls,
            at: self.now,
        });
        let is_late = step.state != StepState::Running;
        if gives == Gives::Steps {
            let chosen = self.chosen(input.steps)?;
            choose(&mut work, chosen);
            self.run(Effect::Reconfigure { thread: thread.clone() });
        }
        if is_late {
            self.tell(&mut work, &key, false);
            work.make_stale_after(&key);
            if work.running().is_none() {
                // The end of the turn sends the new words of the pull requests.
                let leaves = work.step(&key).is_some_and(WorkStep::leaves);
                self.settle(&mut work, &key, if leaves { StepState::Running } else { StepState::Asks });
                work.ended_at = None;
            }
        }
        self.keep_work(work);
        if let Some(turn) = self.running_turn(thread) {
            let done = ReportItem::new(ReportKind::Done, input.summary.trim().to_string(), String::new());
            self.put(Change::Turn(Turn { report: vec![done], ..turn }));
        }
        Ok("Saved. The step is over. Stop here: the app starts the next one.".into())
    }

    /// The runs of the tests that the step had, those that Claude tells, then the last one.
    fn runs_of(&self, step: &WorkStep, given: Vec<RunGiven>, tests: &[StepTest]) -> Vec<TestRun> {
        let count = |found: usize| u32::try_from(found).unwrap_or(u32::MAX);
        let mut runs = step.shown().map(|before| before.runs.clone()).unwrap_or_default();
        runs.extend(given.into_iter().map(|RunGiven { name, passed, failed }| TestRun {
            name,
            passed,
            failed,
            at: None,
        }));
        let passed = tests.iter().filter(|test| test.passes).count();
        let last = TestRun {
            passed: count(passed),
            failed: count(tests.len() - passed),
            at: Some(self.now),
            ..TestRun::default()
        };
        let is_told = |run: &TestRun| step.result.is_some() && (run.passed, run.failed) == (last.passed, last.failed);
        if !tests.is_empty() && !runs.last().is_some_and(is_told) {
            runs.push(last);
        }
        runs
    }

    /// The step that opens the pull requests ends with the delivery.
    pub fn work_shipped(&mut self, delivery: &Delivery, opened: Option<PullId>) -> Result<(), Refusal> {
        let Some(mut work) = self.work_of(&delivery.thread) else { return Ok(()) };
        if opened.is_some() {
            self.follow_work(&work.ticket, Moment::Open)?;
        }
        let is_open = !self.open_turns(&work.thread).is_empty();
        // The user can end the work while the pull requests open.
        let Some(step) = work.steps.iter_mut().find(|step| step.leaves()) else { return Ok(()) };
        let (key, is_running) = (step.key.clone(), step.state == StepState::Running);
        let Some(result) = &mut step.result else { return Ok(()) };
        if let Some(pull) = opened.filter(|pull| !result.pulls.contains(pull)) {
            result.pulls.push(pull);
        }
        // Claude gave these words during the delivery, which has the ones before.
        if result.at > delivery.at && !result.drafts.is_empty() {
            self.keep_work(work.clone());
            if is_running && !delivery.is_sending() && !is_open {
                self.run(Effect::Ship { thread: work.thread, work: work.id });
            }
            return Ok(());
        }
        let mut sends = delivery.steps.iter().filter(|step| step.kind != DeliveryKind::Follow);
        let failed = delivery.steps.iter().find_map(|step| match &step.state {
            DeliveryState::Failed { reason } if step.kind != DeliveryKind::Follow => Some(reason.clone()),
            _ => None,
        });
        if let Some(reason) = failed {
            hold(step, reason);
            if is_running {
                self.settle(&mut work, &key, StepState::Asks);
            }
            self.keep_work(work);
            return Ok(());
        }
        if !sends.all(|step| step.state == DeliveryState::Done) {
            self.keep_work(work);
            return Ok(());
        }
        result.drafts.clear();
        // The end of a turn that runs goes on with the work.
        if is_running && is_open {
            self.keep_work(work);
            return Ok(());
        }
        if is_running {
            return self.conclude(work, &key);
        }
        self.tell(&mut work, &key, false);
        self.keep_work(work);
        Ok(())
    }

    /// The work waits for the user with the reason. During a turn, it does nothing: the end of the turn sends again.
    pub fn not_shipped(&mut self, thread: &ThreadId, reason: String) {
        let Some(mut work) = self.work_of(thread).filter(|_| self.open_turns(thread).is_empty()) else { return };
        let is_leaving = |step: &&mut WorkStep| step.state == StepState::Running && step.leaves();
        let Some(step) = work.steps.iter_mut().find(is_leaving) else { return };
        let key = step.key.clone();
        hold(step, reason);
        self.settle(&mut work, &key, StepState::Asks);
        self.keep_work(work);
    }

    /// The conversation of a work goes, so its work ends too.
    pub(crate) fn end_work_of(&mut self, thread: &ThreadId) -> Result<(), Refusal> {
        let Some(work) = self.work_of(thread).filter(|work| !work.is_done()) else { return self.stop(thread) };
        self.end_work(&work.id)?;
        let work = self.work(&work.id)?;
        self.keep_work(Work { archived: true, ..work });
        Ok(())
    }

    /// The conversation of a work comes back from the archive, and its work with it. Another work on the ticket stays the
    /// only one.
    pub(crate) fn work_comes_back(&mut self, thread: &ThreadId) {
        let Some(work) = self.work_of(thread).filter(|work| work.archived) else { return };
        let is_taken = self.state.works.values().any(|other| other.ticket == work.ticket && !other.is_done());
        let ended_at = work.ended_at.filter(|_| is_taken);
        self.keep_work(Work { archived: false, ended_at, ..work });
    }

    /// The work asks for its own folder when one of its profiles must not write where the user works.
    pub(crate) fn wants_copy(&self, thread: &Thread) -> bool {
        let crew = self.settings().crew;
        let own_copy = |step: &WorkStep| crew.doer(&step.model, &thread.workspace).rights.own_copy;
        self.work_of(&thread.id).is_some_and(|work| work.steps.iter().any(own_copy))
    }
}

/// The change of a step does not leave, and the step says why.
fn hold(step: &mut WorkStep, reason: String) {
    if let Some(result) = &mut step.result {
        result.drafts.clear();
        result.problems = vec![StepProblem { title: reason, blocks: true, ..StepProblem::default() }];
    }
}

/// The next run of the step `key` corrects what the step `by` found.
fn send_back(work: &mut Work, key: &str, by: Option<String>) {
    if let Some(step) = work.steps.iter_mut().find(|step| step.key == key) {
        step.sent_by = by;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;
    use serde_json::{Value, json};
    use std::time::Duration;

    fn tool_start(call: &str, parent: Option<&str>) -> AgentFact {
        AgentFact::ToolStart {
            call: call.into(),
            name: "Agent".into(),
            verb: ToolVerb::Other,
            target: String::new(),
            input: json!({}),
            parent: parent.map(str::to_string),
        }
    }

    /// One ticket, and the work on it.
    struct Play {
        state: State,
        ids: IdGen,
        effects: Vec<Effect>,
        now: Timestamp,
    }

    impl Play {
        fn new(list: &str) -> Self {
            let mut state = State::default();
            let workspace = Workspace {
                id: "ws".into(),
                name: "Work".into(),
                repos: vec!["repo".into()],
                opened_at: Timestamp(0),
                look: WorkspaceLook::default(),
            };
            state.apply(&Change::Workspace(workspace));
            state.apply(&Change::Repo(fixtures::repo("repo", "/code/repo")));
            state.apply(&Change::Ticket(Box::new(Ticket { later: true, ..fixtures::ticket("t") })));
            let crew = CrewSettings::default();
            let list = crew.lists().into_iter().find(|known| known.id == list).unwrap();
            let mut play = Self { state, ids: IdGen::sequence(), effects: Vec::new(), now: Timestamp(9) };
            play.command(Command::StartWork(Box::new(WorkStart {
                id: "work".into(),
                ticket: "t".into(),
                workspace: "ws".into(),
                repos: vec!["repo".into()],
                note: "Only the search".into(),
                steps: crew.planned(&list),
            })));
            play
        }

        fn input(&mut self, input: Input) -> Outcome {
            self.now = Timestamp(self.now.0 + 1);
            let outcome = decide(&self.state, input, &mut Context { now: self.now, ids: &mut self.ids }).unwrap();
            outcome.changes.iter().for_each(|change| self.state.apply(change));
            self.effects = outcome.effects.clone();
            outcome
        }

        fn command(&mut self, command: Command) {
            self.input(Input::Command(command));
        }

        fn refuses(&mut self, command: Command) -> String {
            let context = &mut Context { now: self.now, ids: &mut self.ids };
            decide(&self.state, Input::Command(command), context).unwrap_err().detail
        }

        fn agent(&mut self, fact: AgentFact) -> Outcome {
            let thread = self.work().thread.clone();
            self.input(Input::Fact(Fact::Agent { thread, fact }))
        }

        fn work(&self) -> &Work {
            &self.state.works[&"work".into()]
        }

        fn states(&self) -> String {
            let sign = |step: &WorkStep| match step.state {
                StepState::Waiting => '.',
                StepState::Running => 'r',
                StepState::Asks => '?',
                StepState::Stopped => 'x',
                StepState::Done => 'd',
                StepState::Stale => '~',
            };
            self.work().steps.iter().map(sign).collect()
        }

        /// Claude gives the result of a step.
        fn gives(&mut self, step: &str, more: &Value) -> ToolReply {
            self.gives_from(None, step, more)
        }

        /// `agent` is the call that started the agent that gives the result.
        fn gives_from(&mut self, agent: Option<&str>, step: &str, more: &Value) -> ToolReply {
            let caller = format!("finish-{}", self.now.0);
            self.agent(tool_start(&caller, agent));
            let mut input = json!({ "step": step, "summary": "It is done" });
            input.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
            let tool = tools::AppTool::parse("finish_step", input).unwrap();
            let thread = self.work().thread.clone();
            let fact = Fact::Tool { thread, call: "call".into(), caller: Some(caller), tool };
            let answer = |effect| match effect {
                Effect::AnswerTool { reply, .. } => Some(reply),
                _ => None,
            };
            self.input(Input::Fact(fact)).effects.into_iter().find_map(answer).unwrap()
        }

        fn ends(&mut self, stopped: bool) {
            let usage = Usage::default();
            self.agent(AgentFact::TurnEnd { usage, stopped, error: None, alone: false, reply: None });
        }

        fn does(&mut self, step: &str) {
            self.gives(step, &json!({}));
            self.ends(false);
        }

        fn says(&mut self, turn: &str) {
            let thread = self.work().thread.clone();
            let (turn, text) = (turn.into(), "Why?".into());
            self.command(Command::Send(Outgoing { thread, turn, text, attachments: Vec::new(), when: SendWhen::Now }));
        }

        /// The last step, with the words of its pull request.
        fn at_the_pull_request() -> Self {
            let mut play = Self::new(FIRST_LIST);
            play.does("plan");
            play.go_on("");
            ["code", "tests", "review"].into_iter().for_each(|step| play.does(step));
            play.sends();
            play
        }

        fn sends(&mut self) {
            self.gives("pr", &json!({ "pulls": [{ "title": "Search", "body": "It finds" }] }));
            self.ends(false);
        }

        fn ships(&self) -> bool {
            self.effects.iter().any(|effect| matches!(effect, Effect::Ship { .. }))
        }

        /// The delivery that the engine asks for. It pushes a branch and opens a pull request.
        fn delivers(&mut self) -> DeliveryId {
            self.delivers_and_follows(false)
        }

        fn delivers_and_follows(&mut self, follow: bool) -> DeliveryId {
            let repo = RepoDelivery {
                repo: "repo".into(),
                branch: "b".into(),
                base: "main".into(),
                files: Vec::new(),
                moved: 0,
                commit: None,
                pull: Some(PullDraft { title: "Search".into(), body: String::new() }),
                push: false,
                parent: None,
            };
            let (thread, risks) = (self.work().thread.clone(), Vec::new());
            let plan = DeliveryPlan { thread, repos: vec![repo], follow, risks, tested: None };
            self.command(Command::Deliver(plan));
            self.state.deliveries.values().find(|delivery| delivery.is_open()).unwrap().id.clone()
        }

        fn delivery_moves(&mut self, delivery: &DeliveryId, step: u32, state: DeliveryState, detail: &str) {
            let (delivery, detail) = (delivery.clone(), detail.to_string());
            self.input(Input::Fact(Fact::DeliveryMoved { delivery, step, state, detail, failure: None }));
        }

        fn not_shipped(&mut self, reason: &str) {
            let thread = self.work().thread.clone();
            self.input(Input::Fact(Fact::NotShipped { thread, reason: reason.into() }));
        }

        fn problem(&self) -> Option<&str> {
            let result = self.work().step("pr")?.result.as_ref()?;
            assert!(result.drafts.is_empty() || result.problems.is_empty());
            result.problems.first().map(|problem| problem.title.as_str())
        }

        fn agent_works(&mut self) {
            self.agent(AgentFact::ToolStart {
                call: "agent".into(),
                name: "Agent".into(),
                verb: ToolVerb::Agent,
                target: "Read the code".into(),
                input: Value::Null,
                parent: None,
            });
            self.agent(AgentFact::Backgrounded { call: "agent".into() });
        }

        fn go_on(&mut self, note: &str) {
            self.command(Command::GoOn { work: "work".into(), note: note.into() });
        }

        fn running(&self) -> &Turn {
            let thread = &self.work().thread;
            self.state.turns.values().find(|turn| &turn.thread == thread && turn.state == TurnState::Running).unwrap()
        }
    }

    #[test]
    fn a_work_goes_from_step_to_step_and_stops_where_the_user_reads() {
        let mut play = Play::new(FIRST_LIST);
        let thread = &play.state.threads[&play.work().thread];
        assert_eq!((thread.title.as_str(), thread.work.as_ref()), ("SHOP-1 A ticket", Some(&"work".into())));
        assert!(!play.state.tickets[&"t".into()].later, "the work starts now");
        assert_eq!((play.running().step.as_deref(), play.running().text.as_str()), (Some("plan"), "Only the search"));
        assert_eq!(play.states(), "r....");

        play.does("plan");
        assert_eq!(play.states(), "?....");
        play.go_on("Keep the old name");
        assert_eq!((play.running().step.as_deref(), play.running().text.as_str()), (Some("code"), "Keep the old name"));
        play.does("code");
        play.does("tests");
        assert_eq!((play.states().as_str(), play.running().text.as_str()), ("dddr.", ""));
    }

    #[test]
    fn a_problem_that_blocks_sends_the_work_back_until_it_ran_three_times() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        let wrong = json!({ "problems": [{ "title": "Two paths", "text": "One is open", "blocks": true }] });
        for run in 1..=3 {
            play.does("code");
            play.does("tests");
            assert_eq!(play.work().step("review").map(|step| step.runs), Some(run));
            play.gives("review", &wrong);
            play.ends(false);
            let expected = if run < 3 { "dr~~." } else { "ddd?." };
            assert_eq!(play.states(), expected);
        }
        play.go_on("");
        assert_eq!(play.states(), "ddddr", "the user decides that it can go on");
    }

    #[test]
    fn an_agent_of_a_step_does_not_end_it() {
        let mut play = Play::new(FIRST_LIST);
        play.agent(tool_start("worker", None));
        let reply = play.gives_from(Some("worker"), "plan", &json!({}));
        assert!(matches!(reply, ToolReply::Error(text) if text.contains("you are an agent")));
        assert_eq!(play.work().step("plan").unwrap().result, None);
        assert!(matches!(play.gives("plan", &json!({})), ToolReply::Text(_)));
        play.ends(false);
        assert_eq!(play.states(), "?....");
    }

    #[test]
    fn only_the_step_that_the_work_went_back_to_corrects_the_problems() {
        let wrong = json!({ "problems": [{ "title": "Two paths", "text": "One is open", "blocks": true }] });
        let by = |play: &Play| -> Vec<Option<String>> {
            play.work().steps.iter().map(|step| step.sent_by.clone()).collect()
        };
        let sent = |by: &str| vec![None, Some(by.to_string()), None, None, None];
        let nobody = vec![None; 5];
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        play.does("code");
        play.does("tests");
        play.gives("review", &wrong);
        play.ends(false);
        assert_eq!((play.states().as_str(), by(&play)), ("dr~~.", sent("review")));
        play.does("code");
        assert_eq!((play.states().as_str(), by(&play)), ("ddr~.", nobody.clone()), "the tests correct nothing");

        play.does("tests");
        play.gives("review", &wrong);
        play.ends(false);
        play.ends(true);
        assert_eq!((play.states().as_str(), by(&play)), ("dx~~.", sent("review")));
        let redo = |step: &str| Command::RedoStep { work: "work".into(), step: step.into(), note: String::new() };
        play.command(redo("code"));
        assert_eq!(by(&play), sent("review"), "the problems are still there");
        play.ends(true);
        play.command(redo("plan"));
        play.does("plan");
        play.go_on("");
        assert_eq!((play.states().as_str(), by(&play)), ("dr~~.", nobody), "the new plan can need another change");

        play.does("code");
        play.does("tests");
        play.gives("review", &wrong);
        play.ends(false);
        assert_eq!(play.states(), "ddd?.", "the third time waits for the user");
        play.command(redo("code"));
        assert_eq!(by(&play), sent("review"), "the user asks to correct what the review found");
    }

    #[test]
    fn the_log_tells_each_run_and_who_merged() {
        let mut play = Play::new(FIRST_LIST);
        play.gives("plan", &json!({ "text": "1. One\n2. Two" }));
        play.ends(false);
        play.go_on("");
        play.does("code");
        let tests = |passes| json!([{ "name": "A copy", "passes": passes }, { "name": "Two copies", "passes": true }]);
        let before = json!([{ "name": "Before the change", "failed": 2 }]);
        play.gives("tests", &json!({ "tests": tests(true), "runs": before, "command": "npm test" }));
        play.ends(false);
        play.gives("review", &json!({ "problems": [{ "title": "Two paths", "text": "One is open", "blocks": true }] }));
        play.ends(false);
        play.does("code");
        play.gives("tests", &json!({ "tests": tests(true) }));
        play.ends(false);
        let did: Vec<StepDid> = play.work().log.iter().map(|event| event.did.clone()).collect();
        let tested = StepDid::Tested { passed: 2, failed: 0, back: false };
        let found = StepDid::Found { open: 1, fixed: 0, first: "Two paths".into(), back: true };
        let changed = |again| StepDid::Changed { again };
        assert_eq!(did, [StepDid::Planned { lines: 2 }, changed(false), tested.clone(), found, changed(true), tested]);
        let runs = &play.work().step("tests").unwrap().result.as_ref().unwrap().runs;
        let runs: Vec<_> =
            runs.iter().map(|run| (run.name.as_str(), run.passed, run.failed, run.at.is_some())).collect();
        assert_eq!(runs, [("Before the change", 0, 2, false), ("", 2, 0, true), ("", 2, 0, true)]);
    }

    #[test]
    fn a_step_that_stopped_goes_on_where_it_was() {
        let mut play = Play::new(FIRST_LIST);
        play.ends(true);
        assert_eq!(play.states(), "x....");
        let thread = play.work().thread.clone();
        play.command(Command::Resume { thread });
        assert_eq!((play.states().as_str(), play.work().steps[0].turns.len()), ("r....", 2));
    }

    #[test]
    fn a_failed_test_without_a_step_to_go_back_to_asks_the_user() {
        let mut play = Play::new("code-only");
        play.does("plan");
        play.go_on("");
        play.does("code");
        play.gives("tests", &json!({ "tests": [{ "name": "A copy", "passes": false }] }));
        play.ends(false);
        assert_eq!(play.states(), "dd?");
        play.go_on("");
        assert!(play.work().is_done());
    }

    #[test]
    fn a_step_that_runs_again_waits_for_the_end_of_the_turn() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        play.does("code");
        let redo = |step: &str| Command::RedoStep { work: "work".into(), step: step.into(), note: "One column".into() };
        play.command(redo("plan"));
        assert!(matches!(play.effects[0], Effect::Interrupt { .. }));
        assert_eq!(play.states(), "d~~..");
        play.ends(true);
        assert_eq!((play.states().as_str(), play.running().text.as_str()), ("r~~..", "One column"));
        play.does("plan");
        play.go_on("");
        assert_eq!(play.states(), "dr~..");
        let input = Input::Command(redo("review"));
        let refused = decide(&play.state, input, &mut Context { now: Timestamp(9), ids: &mut play.ids });
        assert_eq!(refused.unwrap_err().code, RefusalCode::WrongState, "this step did not start");
        assert!(play.work().step("code").unwrap().before.is_some(), "the result before stays in sight");
        let thread = play.work().thread.clone();
        let (turn, text) = ("early".into(), "Ask Sam to read it".into());
        let attachments = vec![Attachment::Skill { name: "style".into() }];
        let message = Outgoing { thread, turn, text, attachments: attachments.clone(), when: SendWhen::Now };
        play.command(Command::AskStep { step: "review".into(), message });
        play.command(Command::PlanSteps { work: "work".into(), steps: play.work().planned() });
        play.does("code");
        play.does("tests");
        let turn = play.running();
        let read = (turn.text.as_str(), turn.attachments.clone());
        assert_eq!(read, ("Ask Sam to read it", attachments), "the step reads it when it starts");
    }

    #[test]
    fn a_message_that_waits_goes_to_the_next_run_of_its_step() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        play.does("code");
        for (step, turn, text) in [("plan", "one", "Keep it small"), ("code", "two", "Keep the names")] {
            let thread = play.work().thread.clone();
            let message = Outgoing {
                thread,
                turn: turn.into(),
                text: text.into(),
                attachments: Vec::new(),
                when: SendWhen::AfterTurn,
            };
            play.command(Command::AskStep { step: step.into(), message });
        }
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "One column".into() });
        play.ends(true);
        assert_eq!(play.running().text, "Keep it small\n\nOne column");
        play.does("plan");
        play.go_on("");
        assert_eq!(play.running().text, "Keep the names");
        assert!(play.work().steps.iter().all(|step| step.notes.is_empty()));
        for turn in ["one", "two"] {
            assert!(!play.state.turns.contains_key(&turn.into()), "the start of the step has its words");
        }
    }

    #[test]
    fn a_step_that_starts_again_two_times_in_a_row_keeps_all_the_words() {
        let mut play = Play::new(FIRST_LIST);
        let redo = |note: &str| Command::RedoStep { work: "work".into(), step: "plan".into(), note: note.into() };
        play.command(redo("Shorter"));
        play.command(redo("In French"));
        play.ends(false);
        assert_eq!((play.running().text.as_str(), play.work().steps[0].runs), ("Shorter\n\nIn French", 2));

        play.command(redo("With a table"));
        let unread = play.running().id.clone();
        let changes = play.agent(AgentFact::Unread { turn: unread.clone() }).changes;
        assert!(changes.contains(&Change::TurnGone(play.work().thread.clone(), unread)));
        assert_eq!(play.running().text, "Shorter\n\nIn French\n\nWith a table", "Claude read none of them");
        assert_eq!((play.states().as_str(), play.work().steps[0].runs), ("r....", 2));
    }

    fn stop(play: &mut Play) -> ThreadId {
        let thread = play.work().thread.clone();
        play.command(Command::Stop { thread: thread.clone() });
        thread
    }

    #[test]
    fn a_step_that_the_user_stops_before_claude_read_it_starts_with_all_its_words() {
        let mut play = Play::new(FIRST_LIST);
        let first = play.running().clone();
        stop(&mut play);
        play.agent(AgentFact::Unread { turn: first.id.clone() });
        assert_eq!((play.states().as_str(), play.work().steps[0].runs), ("x....", 0));
        let thread = play.work().thread.clone();
        assert_eq!(play.state.threads[&thread].status, ThreadStatus::Idle);
        play.command(Command::Resume { thread });
        let again = play.running().clone();
        assert_eq!((again.text, again.step), (first.text, first.step), "a start, and not a \"Continue.\"");
        assert_eq!((play.states().as_str(), play.work().steps[0].runs), ("r....", 1));
    }

    #[test]
    fn a_message_to_a_step_that_claude_did_not_read_starts_it_with_all_the_words() {
        let stopped = || {
            let mut play = Play::new(FIRST_LIST);
            let first = play.running().id.clone();
            stop(&mut play);
            play.agent(AgentFact::Unread { turn: first });
            play
        };
        // The process ends before it reads the start of the step.
        let cut = || {
            let mut play = Play::new(FIRST_LIST);
            play.agent(AgentFact::Exited { code: Some(1), detail: String::new(), memory: None, stopped: false });
            play
        };
        for (asks, mut play) in [(false, stopped()), (true, stopped()), (false, cut()), (true, cut())] {
            assert_eq!(play.states(), "x....");
            if asks {
                let (thread, turn) = (play.work().thread.clone(), "why".into());
                let message =
                    Outgoing { thread, turn, text: "Why?".into(), attachments: Vec::new(), when: SendWhen::Now };
                play.command(Command::AskStep { step: "plan".into(), message });
            } else {
                play.says("why");
            }
            let turn = play.running().clone();
            assert_eq!((turn.id.as_str(), turn.text.as_str()), ("why", "Only the search\n\nWhy?"));
            assert_eq!(turn.step.as_deref(), Some("plan"), "Claude gets the task of the step");
            let step = &play.work().steps[0];
            assert_eq!((step.runs, step.turns.as_slice(), step.notes.is_empty()), (1, &["why".into()][..], true));
            assert_eq!(play.states(), "r....");
        }
    }

    fn fails(play: &mut Play, reason: &str) {
        let (usage, error) = (Usage::default(), Some(reason.to_owned()));
        play.agent(AgentFact::TurnEnd { usage, stopped: false, error, alone: false, reply: None });
    }

    #[test]
    fn a_step_that_fails_stops_even_when_a_message_waits() {
        let mut play = Play::new(FIRST_LIST);
        let thread = play.work().thread.clone();
        let (turn, text) = ("later".into(), "And this".into());
        let when = SendWhen::AfterTurn;
        play.command(Command::Send(Outgoing { thread: thread.clone(), turn, text, attachments: Vec::new(), when }));
        fails(&mut play, "API Error: 529");
        assert_eq!(play.states(), "x....", "the user sees that the step does not work");
        play.command(Command::Resume { thread });
        assert_eq!((play.states().as_str(), play.running().text.as_str()), ("r....", "Continue."));
        play.ends(false);
        assert_eq!(play.running().text, "And this");
    }

    #[test]
    fn a_sign_in_does_not_start_an_ended_work() {
        for ends in [false, true] {
            let mut play = Play::new(FIRST_LIST);
            fails(&mut play, SIGNED_OUT);
            if ends {
                play.command(Command::EndWork { work: "work".into() });
            }
            play.input(Input::Fact(Fact::SignedIn { since: Timestamp(0) }));
            let runs = play.state.turns.values().any(|turn| turn.state.is_open());
            assert_eq!((runs, play.work().is_done()), (!ends, ends));
        }
    }

    #[test]
    fn the_end_of_the_limit_does_not_start_an_ended_work() {
        for ends in [false, true] {
            let mut play = Play::new(FIRST_LIST);
            fails(&mut play, LIMIT_REACHED);
            play.agent(AgentFact::Limited { until: play.now + Duration::from_secs(1) });
            assert_eq!(play.states(), "x....");
            if ends {
                play.command(Command::EndWork { work: "work".into() });
            }
            play.now = play.now + Duration::from_secs(60);
            play.input(Input::Fact(Fact::LimitEnded));
            let runs = play.state.turns.values().any(|turn| turn.state.is_open());
            assert_eq!((runs, play.states().starts_with('r')), (!ends, !ends));
        }
    }

    #[test]
    fn a_step_that_starts_again_stops_the_agents_of_the_one_before() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        play.agent_works();
        play.ends(false);
        assert_eq!(play.states(), "dr...");
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "One column".into() });
        assert!(play.effects.iter().any(|effect| matches!(effect, Effect::StopAgents { agent: None, .. })));
        assert_eq!(play.running().text, "One column");
    }

    #[test]
    fn a_stop_after_a_step_that_starts_again_holds_it_with_its_words() {
        let mut play = Play::new(FIRST_LIST);
        play.agent(tool_start("read", None));
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "Shorter".into() });
        stop(&mut play);
        assert_eq!(play.work().then, None);
        play.ends(true);
        assert_eq!(play.states(), "x....", "the stop is the last word of the user");
        let thread = play.work().thread.clone();
        play.command(Command::Resume { thread });
        assert_eq!((play.states().as_str(), play.running().text.as_str()), ("r....", "Shorter"));
        assert!(play.work().steps[0].notes.is_empty());
    }

    #[test]
    fn a_step_that_only_waited_stops_with_the_thread() {
        let mut play = Play::new(FIRST_LIST);
        let first = play.running().clone();
        let waits = Turn { state: TurnState::Queued, sent: false, ..first.clone() };
        play.state.apply(&Change::Turn(waits));
        let thread = stop(&mut play);
        assert_eq!((play.states().as_str(), play.work().steps[0].runs), ("x....", 0));
        play.command(Command::Resume { thread });
        assert_eq!((play.states().as_str(), play.running().text.clone()), ("r....", first.text));
    }

    #[test]
    fn a_step_that_a_crash_cut_before_claude_read_it_starts_again_with_its_words() {
        let mut play = Play::new(FIRST_LIST);
        play.agent(tool_start("read", None));
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "Shorter".into() });
        play.ends(true);
        play.input(Input::Fact(Fact::EngineStarted));
        assert_eq!(play.states(), "x....");
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "In French".into() });
        assert_eq!((play.running().text.as_str(), play.work().steps[0].runs), ("Shorter\n\nIn French", 2));
    }

    #[test]
    fn a_crash_keeps_the_words_of_a_step_that_waits_to_start_again() {
        let mut play = Play::new(FIRST_LIST);
        play.agent(tool_start("read", None));
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "Shorter".into() });
        play.input(Input::Fact(Fact::EngineStarted));
        assert_eq!((play.states().as_str(), play.work().then.as_ref()), ("x....", None));
        let thread = play.work().thread.clone();
        play.command(Command::Resume { thread });
        assert_eq!((play.states().as_str(), play.running().text.as_str()), ("r....", "Shorter"));
    }

    #[test]
    fn a_stop_ends_a_step_whose_agents_work_alone() {
        let mut play = Play::new(FIRST_LIST);
        play.agent_works();
        play.ends(false);
        assert_eq!(play.states(), "r....");
        stop(&mut play);
        assert!(play.effects.iter().any(|effect| matches!(effect, Effect::StopAgents { agent: None, .. })));
        assert_eq!(play.states(), "x....");
    }

    #[test]
    fn a_step_starts_again_when_the_stop_had_to_end_the_process() {
        let mut play = Play::new(FIRST_LIST);
        play.agent(tool_start("read", None));
        let first = play.running().id.clone();
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "Shorter".into() });
        let ended = play.agent(AgentFact::Exited { code: None, detail: String::new(), memory: None, stopped: true });
        let is_stopped = |change: &Change| matches!(change, Change::Turn(turn) if turn.id == first && turn.state == TurnState::Stopped && turn.sent);
        assert!(ended.changes.iter().any(is_stopped), "{:?}", ended.changes);
        assert_eq!((play.states().as_str(), play.running().text.as_str()), ("r....", "Shorter"));
    }

    #[test]
    fn a_step_without_a_result_stops_and_a_message_wakes_it() {
        let mut play = Play::new(FIRST_LIST);
        play.ends(false);
        assert_eq!(play.states(), "x....");
        let message = |play: &Play, turn: &str| Outgoing {
            thread: play.work().thread.clone(),
            turn: turn.into(),
            text: "Why?".into(),
            attachments: Vec::new(),
            when: SendWhen::Now,
        };
        play.command(Command::Send(message(&play, "again")));
        assert_eq!(play.states(), "r....");
        assert!(play.work().steps[0].turns.contains(&"again".into()));
        play.does("plan");
        play.go_on("");
        play.does("code");
        play.ends(true);
        play.command(Command::AskStep { step: "plan".into(), message: message(&play, "about the plan") });
        assert_eq!(play.states(), "ddx..", "a question about an old step changes nothing");
        assert_eq!(play.work().step_of(&"about the plan".into()).map(|step| step.key.as_str()), Some("plan"));
        play.does("plan");
        assert_eq!(play.states(), "?~~..", "a new plan makes the rest doubtful");
        play.go_on("");
        assert_eq!(play.states(), "dr~..");
    }

    #[test]
    fn claude_can_choose_the_steps() {
        let mut play = Play::new("claude-decides");
        let reply = play.gives("choose", &json!({ "steps": [{ "step": "deploy" }] }));
        assert!(matches!(reply, ToolReply::Error(text) if text.contains("`code`")));
        play.gives("choose", &json!({ "steps": [{ "step": "code" }, { "step": "tests", "stop": true }] }));
        play.ends(false);
        let keys: Vec<&str> = play.work().steps.iter().map(|step| step.key.as_str()).collect();
        assert_eq!((keys, play.states().as_str()), (vec!["choose", "code", "tests"], "dr."));
    }

    #[test]
    fn a_new_choice_takes_the_place_of_the_first_one() {
        let mut play = Play::new("claude-decides");
        play.gives("choose", &json!({ "steps": [{ "step": "code" }, { "step": "tests" }] }));
        play.ends(false);
        play.does("code");
        play.does("tests");
        play.command(Command::RedoStep { work: "work".into(), step: "choose".into(), note: String::new() });
        play.gives("choose", &json!({ "steps": [{ "step": "plan", "stop": true }, { "step": "code" }] }));
        play.ends(false);
        let keys: Vec<&str> = play.work().steps.iter().map(|step| step.key.as_str()).collect();
        assert_eq!((keys, play.states().as_str()), (vec!["choose", "plan", "code"], "dr~"));
        assert!(play.work().step("code").unwrap().shown().is_some(), "the result before stays in sight");
    }

    #[test]
    fn a_pull_request_leaves_at_the_end_of_its_step() {
        let mut play = Play::new("code-only");
        play.does("plan");
        assert!(matches!(play.gives("plan", &json!({ "summary": " " })), ToolReply::Error(_)));
        let mut play = Play::at_the_pull_request();
        assert!(play.ships());
        play.not_shipped("A secret");
        assert_eq!((play.states().as_str(), play.problem()), ("dddd?", Some("A secret")));

        play.command(Command::RedoStep { work: "work".into(), step: "pr".into(), note: String::new() });
        assert!(matches!(play.gives("pr", &json!({})), ToolReply::Error(_)), "it needs the words");
        play.sends();
        let delivery = play.delivers();
        play.state.apply(&Change::Pull(Box::new(fixtures::pull("p"))));
        play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
        play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
        assert_eq!(play.states(), "dddd?");
        assert_eq!(play.work().steps[4].result.as_ref().unwrap().pulls, ["p".into()]);
        let mut asked = Play { state: play.state.clone(), ids: IdGen::sequence(), effects: Vec::new(), now: play.now };
        let of = |state, reviewers| Pull { mine: true, state, reviewers, ..fixtures::pull("p") };
        let sees = |pull| Input::Fact(Fact::PullSeen { pull, notice: None, workspace: None });
        let reader = Reviewer { login: "robin".into(), state: ReviewerState::Asked, at: None, old: false };
        asked.input(sees(of(PullState::Open, vec![reader.clone()])));
        assert_eq!(asked.states(), "dddd?", "the user still decides");
        asked.input(sees(of(PullState::Merged, vec![reader])));
        assert!(asked.work().is_done(), "nothing waits for a merged pull request");
        let did: Vec<_> = asked.work().log.iter().rev().map(|event| event.did.clone()).take(3).collect();
        let pull = PullId::from("p");
        let robin = StepDid::Asked { pull: pull.clone(), login: "robin".into() };
        assert_eq!(did, [StepDid::Merged { pull: pull.clone() }, robin, StepDid::Opened { pull }]);
        play.go_on("");
        assert!(play.work().is_done());
        play.command(Command::PlanSteps {
            work: "work".into(),
            steps: vec![PlannedStep {
                model: StepModel::all_of_the_app()[1].clone(),
                back: None,
                max: 0,
                workers: 0,
                notes: Vec::new(),
            }],
        });
        assert_eq!((play.work().steps[5].key.as_str(), play.work().is_done()), ("code-2", false));
    }

    #[test]
    fn a_paused_work_starts_no_step_and_an_ended_one_stops() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        play.command(Command::PauseWork { work: "work".into(), on: true });
        play.does("code");
        assert_eq!(play.states(), "dd...");
        play.command(Command::PauseWork { work: "work".into(), on: false });
        assert_eq!(play.states(), "ddr..");
        play.input(Input::Fact(Fact::EngineStarted));
        assert_eq!(play.states(), "ddx..");
        play.command(Command::EndWork { work: "work".into() });
        assert!(play.work().is_done() && play.work().is_left());
        play.command(Command::PauseWork { work: "work".into(), on: false });
        assert!(!play.work().is_done());
        assert_eq!(play.states(), "ddx..");
    }

    #[test]
    fn a_new_change_leaves_while_the_checks_of_the_last_one_run() {
        let mut play = Play::at_the_pull_request();
        let delivery = play.delivers_and_follows(true);
        play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
        play.input(Input::Fact(Fact::PullSeen {
            pull: fixtures::pull("p"),
            notice: None,
            workspace: Some("ws".into()),
        }));
        play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
        assert_eq!(play.states(), "dddd?", "the page shows the pull request during the checks");
        play.command(Command::RedoStep { work: "work".into(), step: "code".into(), note: String::new() });
        ["code", "tests", "review"].into_iter().for_each(|step| play.does(step));
        play.sends();
        assert!(play.ships(), "only the checks run");
        play.delivery_moves(&delivery, 2, DeliveryState::Done, "");
        assert!(!play.work().step("pr").unwrap().result.as_ref().unwrap().drafts.is_empty(), "the new words stay");
    }

    #[test]
    fn a_step_that_waits_for_the_user_holds_the_ones_after_it() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        play.does("code");
        play.gives("tests", &json!({ "problems": [{ "title": "One test fails" }] }));
        let mut work = play.work().clone();
        for step in &mut work.steps[1..3] {
            step.state = StepState::Asks;
        }
        play.state.apply(&Change::Work(Box::new(work)));
        play.go_on("");
        assert_eq!(play.states(), "dd?..", "the failed test still waits for its answer");
        play.go_on("");
        assert_eq!(play.states(), "dddr.");
    }

    #[test]
    fn the_next_steps_keep_the_model_that_the_user_chose() {
        let mut play = Play::new(FIRST_LIST);
        let thread = play.work().thread.clone();
        let own = Some("opus".to_string());
        play.command(Command::SetModel { thread: thread.clone(), model: own.clone() });
        play.command(Command::SetEffort { thread: thread.clone(), effort: Some(Effort::High) });
        play.does("plan");
        play.go_on("");
        let led = &play.state.threads[&thread];
        assert_eq!((&led.model, led.effort), (&own, Some(Effort::High)));
    }

    #[test]
    fn a_message_during_the_delivery_does_not_lose_the_pull_request() {
        let mut play = Play::at_the_pull_request();
        play.says("why");
        play.not_shipped("Wait for the end of the turn");
        assert_eq!((play.states().as_str(), play.problem()), ("ddddr", None));
        play.ends(false);
        assert!(play.ships(), "the change leaves after the turn");

        let delivery = play.delivers();
        play.says("and now");
        play.ends(false);
        assert!(!play.ships(), "it leaves already");
        play.says("again");
        let state = DeliveryState::Failed { reason: "The remote refused".into() };
        play.delivery_moves(&delivery, 0, state, "");
        play.ends(false);
        assert_eq!((play.states().as_str(), play.problem()), ("dddd?", Some("The remote refused")));
    }

    #[test]
    fn new_words_for_the_pull_request_leave_after_the_delivery_of_the_ones_before() {
        let other = json!({ "pulls": [{ "title": "Search again", "body": "It finds more" }] });
        let words = |play: &Play| -> Vec<String> {
            let result = play.work().step("pr").unwrap().result.clone().unwrap();
            result.drafts.into_iter().map(|draft| draft.title).collect()
        };
        for turn_ends_first in [true, false] {
            let mut play = Play::at_the_pull_request();
            play.state.apply(&Change::Pull(Box::new(fixtures::pull("p"))));
            let delivery = play.delivers();
            play.says("change-the-title");
            play.gives("pr", &other);
            play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
            if turn_ends_first {
                play.ends(false);
                assert!(!play.ships(), "the first delivery is not over");
            }
            play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
            assert_eq!((play.states().as_str(), words(&play)), ("ddddr", vec!["Search again".to_string()]));
            if !turn_ends_first {
                assert!(!play.ships(), "Claude can still change them");
                play.ends(false);
            }
            assert!(play.ships());
            let delivery = play.delivers();
            play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
            play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
            assert_eq!((play.states().as_str(), words(&play)), ("dddd?", Vec::new()));
        }
    }

    #[test]
    fn a_turn_during_the_delivery_ends_the_step_when_it_ends() {
        let mut play = Play::at_the_pull_request();
        play.state.apply(&Change::Pull(Box::new(fixtures::pull("p"))));
        let delivery = play.delivers();
        play.says("why");
        play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
        play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
        assert_eq!(play.states(), "ddddr", "Claude can still give other words");
        play.ends(false);
        assert_eq!((play.states().as_str(), play.ships()), ("dddd?", false));
    }

    #[test]
    fn new_words_after_the_end_of_the_step_leave_too() {
        let mut play = Play::at_the_pull_request();
        play.state.apply(&Change::Pull(Box::new(fixtures::pull("p"))));
        let delivery = play.delivers();
        play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
        play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
        play.go_on("");
        assert!(play.work().is_done());
        play.says("change-the-title");
        play.sends();
        assert_eq!((play.states().as_str(), play.ships()), ("ddddr", true));
    }

    #[test]
    fn the_words_of_a_turn_that_the_user_stopped_leave_when_the_user_goes_on() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.go_on("");
        ["code", "tests", "review"].into_iter().for_each(|step| play.does(step));
        play.gives("pr", &json!({ "pulls": [{ "title": "Search", "body": "It finds" }] }));
        play.ends(true);
        assert_eq!((play.states().as_str(), play.ships()), ("dddd?", false));
        play.go_on("");
        assert_eq!((play.states().as_str(), play.ships()), ("ddddr", true));
    }

    #[test]
    fn a_step_starts_again_one_time_when_a_message_waits_after_a_crash() {
        let mut play = Play::new(FIRST_LIST);
        let thread = play.work().thread.clone();
        play.agent(tool_start("read", None));
        let wait = |turn: &str| Outgoing {
            thread: thread.clone(),
            turn: turn.into(),
            text: "And this".into(),
            attachments: Vec::new(),
            when: SendWhen::AfterTurn,
        };
        play.command(Command::Send(wait("later")));
        play.input(Input::Fact(Fact::EngineStarted));
        assert_eq!(play.states(), "x....");
        play.command(Command::RedoStep { work: "work".into(), step: "plan".into(), note: "Shorter".into() });
        let text = play.running().text.clone();
        assert_eq!((play.states().as_str(), text.as_str()), ("r....", "And this\n\nShorter"), "no word is lost");
        assert_eq!(play.work().then, None);
        play.does("plan");
        assert_eq!((play.states().as_str(), play.work().steps[0].runs), ("?....", 2), "it does not run a third time");
    }

    #[test]
    fn a_changed_message_of_a_step_starts_this_step_again() {
        let mut play = Play::new(FIRST_LIST);
        let first = play.running().id.clone();
        play.does("plan");
        play.go_on("Only the names");
        let code = play.running().id.clone();
        play.does("code");
        play.ends(true);
        let thread = play.work().thread.clone();
        let rewound = |dropped: &[&TurnId], step: (&str, u32), text: &str| {
            let (dropped, stay) = (dropped.iter().copied().cloned().collect(), Vec::new());
            let step = Some((step.0.to_string(), step.1));
            let next = Some(Again { text: text.into(), attachments: Vec::new(), step });
            Input::Fact(Fact::Rewound { thread: thread.clone(), at: None, dropped, next, stay })
        };
        play.input(rewound(&[&code], ("code", 1), "Only the dates"));
        assert_eq!((play.states().as_str(), play.work().steps[1].runs), ("dr~..", 1), "the first run is not in it");
        assert_eq!((play.running().step.as_deref(), play.running().text.as_str()), (Some("code"), "Only the dates"));
        assert_eq!(play.work().note, "Only the search");
        play.ends(true);
        play.input(rewound(&[&first], ("plan", 1), "All the pages"));
        assert_eq!((play.states().as_str(), play.work().note.as_str()), ("r~~..", "All the pages"));
        play.ends(true);
        play.input(rewound(&[], ("gone", 1), "Go"));
        assert_eq!((play.running().step.as_deref(), play.running().text.as_str()), (None, "Go"));
    }

    #[test]
    fn the_end_of_a_work_during_the_delivery_keeps_the_pull_request_that_opened() {
        let mut play = Play::at_the_pull_request();
        let delivery = play.delivers();
        play.command(Command::EndWork { work: "work".into() });
        play.state.apply(&Change::Pull(Box::new(fixtures::pull("p"))));
        play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
        play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
        assert_eq!((play.states().as_str(), play.work().is_done()), ("ddddx", true), "the work does not start again");
        assert_eq!(play.work().step("pr").unwrap().result.as_ref().unwrap().pulls, ["p".into()]);
    }

    #[test]
    fn a_new_start_of_the_app_says_that_the_pull_request_did_not_open() {
        let mut play = Play::at_the_pull_request();
        play.input(Input::Fact(Fact::EngineStarted));
        assert_eq!((play.states().as_str(), play.problem()), ("dddd?", Some(CUT)));
    }

    #[test]
    fn a_second_run_of_the_step_keeps_the_open_pull_request() {
        let mut play = Play::at_the_pull_request();
        let delivery = play.delivers();
        play.state.apply(&Change::Pull(Box::new(fixtures::pull("p"))));
        play.delivery_moves(&delivery, 0, DeliveryState::Done, "b");
        play.delivery_moves(&delivery, 1, DeliveryState::Done, &fixtures::pull("p").url);
        play.command(Command::RedoStep { work: "work".into(), step: "pr".into(), note: String::new() });
        play.sends();
        assert_eq!(play.work().step("pr").unwrap().result.as_ref().unwrap().pulls, ["p".into()]);
    }

    #[test]
    fn a_work_goes_on_when_its_conversation_comes_back_from_the_archive() {
        let mut play = Play::new(FIRST_LIST);
        let thread = play.work().thread.clone();
        play.does("plan");
        let archive = || Command::Archive { thread: thread.clone() };
        let back = || Command::Unarchive { thread: thread.clone() };
        play.command(archive());
        assert!(play.work().is_done());
        play.command(back());
        assert_eq!((play.states().as_str(), play.work().is_done()), ("?....", false));
        play.command(Command::EndWork { work: "work".into() });
        play.command(archive());
        play.command(back());
        assert!(play.work().is_done(), "the user ended it before");
    }

    #[test]
    fn a_message_after_the_end_does_not_start_the_work_again() {
        let mut play = Play::new(FIRST_LIST);
        play.command(Command::EndWork { work: "work".into() });
        play.ends(true);
        play.says("why");
        assert_eq!((play.states().as_str(), play.work().is_done()), ("x....", true));
        play.ends(false);
        assert_eq!(play.states(), "x....");
        assert!(play.work().steps[0].turns.contains(&"why".into()), "the message shows with its step");
    }

    #[test]
    fn an_ended_work_keeps_its_question_and_starts_nothing() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.command(Command::EndWork { work: "work".into() });
        assert_eq!((play.states().as_str(), play.work().is_done()), ("?....", true), "the plan still waits");
        let go_on = Command::GoOn { work: "work".into(), note: String::new() };
        assert!(play.refuses(go_on).contains("Reopen it first"));

        let thread = play.work().thread.clone();
        let message =
            Outgoing { thread, turn: "why".into(), text: "Why?".into(), attachments: Vec::new(), when: SendWhen::Now };
        play.command(Command::AskStep { step: "code".into(), message });
        assert_eq!(play.running().text, "Why?", "the message leaves, because the step never starts");
        assert_eq!(play.work().step("code").unwrap().notes, []);
        play.ends(false);

        let mut steps = play.work().planned();
        steps.truncate(1);
        play.command(Command::PlanSteps { work: "work".into(), steps });
        assert_eq!((play.states().as_str(), play.work().is_done()), ("?.", true), "a new list does not reopen it");
        play.command(Command::PauseWork { work: "work".into(), on: false });
        play.go_on("");
        assert_eq!((play.states().as_str(), play.work().is_done()), ("dr", false));
    }

    #[test]
    fn a_question_about_a_result_does_not_write_it_again() {
        let mut play = Play::new(FIRST_LIST);
        play.does("plan");
        play.says("why");
        play.ends(false);
        assert_eq!((play.states().as_str(), play.work().log.len()), ("?....", 1));
        play.says("shorter");
        play.does("plan");
        assert_eq!(play.work().log.len(), 2, "Claude gave another plan");
    }

    #[test]
    fn the_end_of_the_conversation_ends_its_work() {
        let mut play = Play::new(FIRST_LIST);
        let thread = play.work().thread.clone();
        play.command(Command::Archive { thread });
        assert!(play.work().is_done());
        assert_eq!(play.effects.iter().filter(|effect| matches!(effect, Effect::Interrupt { .. })).count(), 1);
    }

    #[test]
    fn a_step_stops_when_claude_code_ends_while_its_agents_work() {
        let mut play = Play::new(FIRST_LIST);
        play.agent_works();
        play.ends(false);
        assert_eq!(play.states(), "r....");
        play.agent(AgentFact::Exited { code: Some(1), detail: String::new(), memory: None, stopped: false });
        assert_eq!(play.states(), "x....", "nothing starts it again");

        let mut play = Play::at_the_pull_request();
        play.agent(AgentFact::Exited { code: Some(0), detail: String::new(), memory: None, stopped: false });
        assert_eq!((play.states().as_str(), play.problem()), ("ddddr", None), "the change still leaves");
    }

    #[test]
    fn a_work_makes_room_in_its_own_conversation() {
        let mut play = Play::new(FIRST_LIST);
        play.agent(AgentFact::Ready(SessionFacts { session: "s".into(), model: None }));
        play.does("plan");
        let thread = play.work().thread.clone();
        play.command(Command::StartFresh { thread: thread.clone() });
        assert_eq!((play.running().text.as_str(), &play.running().thread), ("/compact", &thread));
        assert!(!play.effects.iter().any(|effect| matches!(effect, Effect::Summarize { .. })));
        play.ends(false);
        assert_eq!((play.states().as_str(), play.work().log.len()), ("?....", 1));
    }

    #[test]
    fn a_step_goes_on_while_its_agents_work_in_the_background() {
        let mut play = Play::new(FIRST_LIST);
        play.agent_works();
        play.ends(false);
        assert_eq!(play.states(), "r....");
        play.agent(AgentFact::Woke);
        assert_eq!(play.work().steps[0].turns.len(), 2);
        play.does("plan");
        assert_eq!(play.states(), "?....");
    }

    #[test]
    fn the_end_of_a_work_stops_its_agents() {
        let mut play = Play::new(FIRST_LIST);
        play.agent_works();
        play.command(Command::EndWork { work: "work".into() });
        assert!(play.effects.iter().any(|effect| matches!(effect, Effect::StopAgents { agent: None, .. })));
        let is_at_work = |step: &Step| matches!(&step.body, StepBody::Tool(tool) if !tool.stopped);
        assert!(!play.state.calls.values().any(is_at_work), "no subagent shows as at work");
    }

    #[test]
    fn a_work_has_its_own_folder() {
        let play = Play::new(FIRST_LIST);
        assert!(play.effects.iter().any(|effect| matches!(effect, Effect::Worktree { .. })));
    }
}
