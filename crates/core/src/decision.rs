use crate::*;
use std::time::Duration;

pub use protocol::PLAN_DONE;

/// The time to take back a new answer. The message that has the button shows a little less long.
const ANSWER_HOLD: Duration = Duration::from_secs(8);

impl Draft<'_> {
    pub fn ask(
        &mut self,
        workspace: WorkspaceId,
        thread: Option<ThreadId>,
        turn: Option<TurnId>,
        kind: DecisionKind,
    ) -> DecisionId {
        let id: DecisionId = self.id();
        self.put(Change::Decision(Decision {
            id: id.clone(),
            workspace,
            thread: thread.clone(),
            turn,
            kind,
            created_at: self.now,
            answer: None,
            answered_at: None,
            expired: false,
            before: Vec::new(),
            next: None,
        }));
        self.run(Effect::Notify { decision: id.clone() });
        if let Some(thread) = thread {
            let _ = self.settle_status(&thread);
        }
        id
    }

    pub fn decide(&mut self, id: &DecisionId, answer: Answer) -> Result<(), Refusal> {
        // The state forgets a closed question, so an unknown one is also too late.
        let Some(decision) = self.decision(id).ok().filter(Decision::is_open) else {
            // Two views can close the same question. The second one finds it closed, as it wanted.
            if answer == Answer::Dismiss {
                return Ok(());
            }
            return Err(Refusal::new(RefusalCode::Expired, "the question no longer waits for an answer"));
        };
        match (&decision.kind, &answer) {
            (DecisionKind::Permission { call, rule, tool, .. }, Answer::Allow { always }) => {
                let thread = thread_of(&decision)?;
                self.run(Effect::AnswerPermission {
                    thread: thread.clone(),
                    call: call.clone(),
                    allow: true,
                    rule: rule.clone().filter(|_| *always),
                    message: None,
                });
                if tool == PLAN_DONE {
                    self.run(Effect::SetMode { thread: thread.clone(), mode: Mode::Auto });
                    let thread = self.thread(&thread)?;
                    self.put(Change::Thread(Thread { mode: Mode::Auto, ..thread }));
                }
            }
            (DecisionKind::Permission { call, .. }, Answer::Deny { reason }) => {
                let thread = thread_of(&decision)?;
                self.run(Effect::AnswerPermission {
                    thread,
                    call: call.clone(),
                    allow: false,
                    rule: None,
                    message: reason.clone(),
                });
            }
            (DecisionKind::Question { .. }, Answer::Choose { .. }) => {
                let words = said(&decision, &answer)?;
                self.reply(&decision, words)?;
            }
            (DecisionKind::Question { .. }, Answer::Dismiss) => {
                if self.claude_waits(&decision)? {
                    self.reply(&decision, NO_ANSWER.into())?;
                }
            }
            (DecisionKind::Rule(rule), Answer::SaveRule { text }) => {
                self.run(Effect::WriteRule { rule: rule.clone(), text: text.clone() });
            }
            (DecisionKind::Stale(line), Answer::SaveRule { text }) => {
                self.run(Effect::FixStale { line: line.clone(), text: text.clone() });
            }
            (DecisionKind::Withdraw { pull, point, .. }, Answer::Allow { .. }) => {
                let words = match self.message(point) {
                    Ok(message) if message.state.is_editable() => {
                        self.put(Change::MessageGone(pull.clone(), point.clone()));
                        "The user agreed. The point is gone."
                    }
                    Ok(_) => "The point is no longer a draft. It stays.",
                    Err(_) => "The point is gone already.",
                };
                self.reply(&decision, words.into())?;
            }
            (DecisionKind::Withdraw { .. }, Answer::Deny { reason }) => {
                let words = match reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty()) {
                    Some(reason) => format!("The point stays. The user says: {reason}"),
                    None => "The user keeps the point.".into(),
                };
                self.reply(&decision, words)?;
            }
            (DecisionKind::Withdraw { .. }, Answer::Dismiss) => {
                self.reply(&decision, "The user keeps the point.".into())?;
            }
            (DecisionKind::Rewrite { point, kind, title, text, .. }, Answer::Allow { .. }) => {
                let words = match self.message(point) {
                    Ok(message) if message.state.is_editable() => {
                        self.rewrite(message, *kind, title.clone(), text.clone());
                        "The user agreed. The point has your text."
                    }
                    Ok(_) => "The point is no longer a draft. It stays.",
                    Err(_) => "The point is gone.",
                };
                self.reply(&decision, words.into())?;
            }
            (DecisionKind::Rewrite { .. }, Answer::Deny { reason }) => {
                let words = match reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty()) {
                    Some(reason) => format!("The point keeps the text of the user. The user says: {reason}"),
                    None => "The user keeps their text.".into(),
                };
                self.reply(&decision, words)?;
            }
            (DecisionKind::Rewrite { .. }, Answer::Dismiss) => {
                self.reply(&decision, "The user keeps their text.".into())?;
            }
            (DecisionKind::Conflict { repo, path }, Answer::Keep { side }) => {
                self.run(Effect::Resolve { repo: repo.clone(), path: path.clone(), side: *side });
            }
            (DecisionKind::Rule(_) | DecisionKind::Stale(_), Answer::Dismiss | Answer::Deny { .. })
            | (
                DecisionKind::PullArrived { .. }
                | DecisionKind::MessagesReady { .. }
                | DecisionKind::FaultStudied { .. },
                Answer::Dismiss,
            ) => {}
            _ => return Err(Refusal::new(RefusalCode::Invalid, "this answer does not fit the question")),
        }
        let thread = decision.thread.clone();
        self.put(Change::Decision(Decision { answer: Some(answer), answered_at: Some(self.now), ..decision }));
        if let Some(thread) = thread {
            self.settle_status(&thread)?;
        }
        Ok(())
    }

    /// If Claude still waits, the answer goes to its tool call. If not, it becomes a new message.
    fn reply(&mut self, decision: &Decision, words: String) -> Result<(), Refusal> {
        if self.claude_waits(decision)? {
            self.run(Effect::AnswerTool { call: decision.id.as_str().into(), reply: ToolReply::Text(words) });
            return Ok(());
        }
        let DecisionKind::Question { text, .. } = &decision.kind else { return Ok(()) };
        let thread = self.thread(&thread_of(decision)?)?;
        let turn = self.id();
        let message = format!("{text}\n\n{words}");
        self.start_turn(thread, turn, Origin::You, message, Vec::new(), SendWhen::Now)
    }

    fn claude_waits(&self, decision: &Decision) -> Result<bool, Refusal> {
        let thread = thread_of(decision)?;
        let turn_waits = decision.turn.is_some() && self.running_turn(&thread).map(|turn| turn.id) == decision.turn;
        Ok(turn_waits || self.agent_waits(&thread, &decision.kind))
    }

    /// A subagent in the background waits for its answer after the turn that started it.
    fn agent_waits(&self, thread: &ThreadId, kind: &DecisionKind) -> bool {
        let DecisionKind::Question { text, .. } = kind else { return false };
        self.state.calls.values().filter(|step| &step.thread == thread).any(|step| match &step.body {
            StepBody::Tool(tool) => {
                tool.name.ends_with("__ask_decision")
                    && tool.input.get("question").is_some_and(|question| question == text)
                    && tool.parent.as_ref().is_some_and(|agent| self.works(agent))
            }
            _ => false,
        })
    }

    /// The user gives another answer to a closed question. The page shows it at once, and Claude gets it when the hold
    /// ends.
    pub fn change_answer(&mut self, known: Decision, answer: Answer) -> Result<(), Refusal> {
        let decision = self.decision(&known.id).unwrap_or(known);
        self.thread(&thread_of(&decision)?)?;
        said(&decision, &answer)?;
        let Some(old) = &decision.answer else {
            return Err(wrong_state("the question waits for its first answer"));
        };
        if *old == answer {
            return self.keep_answer(&decision.id);
        }
        let at = self.now + ANSWER_HOLD;
        self.run(Effect::HoldAnswer { decision: decision.id.clone(), at });
        self.put(Change::Decision(Decision { next: Some(NextAnswer { answer, at }), ..decision }));
        Ok(())
    }

    /// The user takes back a new answer that Claude does not have yet.
    pub fn keep_answer(&mut self, id: &DecisionId) -> Result<(), Refusal> {
        match self.decision(id).ok().filter(|decision| decision.next.is_some()) {
            Some(decision) => {
                self.put(Change::Decision(Decision { next: None, ..decision }));
                Ok(())
            }
            None => Err(Refusal::new(RefusalCode::Expired, "Claude has the answer already")),
        }
    }

    /// Claude gets the new answer. A work goes back to the step that asked the question. Another conversation gets a
    /// message. The first answer stays in the history of the question.
    pub fn answer_held(&mut self, id: &DecisionId, text: String) -> Result<(), Refusal> {
        let Ok(decision) = self.decision(id) else { return Ok(()) };
        let Some(next) = decision.next.clone().filter(|next| next.at <= self.now) else { return Ok(()) };
        let (thread, turn) = (thread_of(&decision)?, decision.turn.clone());
        let mut before = decision.before.clone();
        let old = decision.answer.clone().zip(decision.answered_at);
        before.extend(old.map(|(answer, at)| PastAnswer { answer, at }));
        self.put(Change::Decision(Decision {
            answer: Some(next.answer),
            answered_at: Some(self.now),
            before,
            next: None,
            ..decision
        }));
        let thread = self.thread(&thread)?;
        let work = thread.work.as_ref().and_then(|work| self.work(work).ok());
        let step = work.and_then(|work| Some((work.step_of(turn.as_ref()?)?.key.clone(), work.id)));
        if let Some((step, work)) = step {
            return self.redo_step(&work, &step, &text);
        }
        let turn = self.id();
        self.start_turn(thread, turn, Origin::You, text, Vec::new(), SendWhen::Now)
    }

    /// The new answers that Claude did not get before the engine stopped.
    pub fn hold_answers(&mut self) {
        let held = |decision: &Decision| Some((decision.id.clone(), decision.next.as_ref()?.at));
        let held: Vec<_> = self.state.decisions.values().filter_map(held).collect();
        for (decision, at) in held {
            self.run(Effect::HoldAnswer { decision, at });
        }
    }

    /// Claude Code no longer waits for these answers. A question stays open, because its answer can
    /// start a new turn.
    pub fn expire_permissions(&mut self, thread: &ThreadId) {
        for decision in self.open_decisions(thread) {
            if matches!(decision.kind, DecisionKind::Permission { .. }) {
                self.put(Change::Decision(Decision { expired: true, ..decision }));
            }
        }
    }

    /// One alert for each line. The user can close it, and it does not come back.
    pub fn stale_found(&mut self, workspace: WorkspaceId, line: StaleLine) {
        let is_same = |known: &StaleLine| StaleLine { proposal: line.proposal.clone(), ..known.clone() } == line;
        let known = self.state.decisions.values().any(|d| matches!(&d.kind, DecisionKind::Stale(l) if is_same(l)));
        if !known {
            self.ask(workspace, None, None, DecisionKind::Stale(line));
        }
    }

    pub fn close_notices(&mut self, pull: &PullId) {
        let notices: Vec<Decision> = self
            .state
            .decisions
            .values()
            .filter(|d| {
                matches!(&d.kind, DecisionKind::PullArrived { pull: p } | DecisionKind::MessagesReady { pull: p, .. } if p == pull)
            })
            .cloned()
            .collect();
        for decision in notices {
            self.put(Change::Decision(Decision {
                answer: Some(Answer::Dismiss),
                answered_at: Some(self.now),
                ..decision
            }));
        }
    }
}

fn thread_of(decision: &Decision) -> Result<ThreadId, Refusal> {
    decision.thread.clone().ok_or_else(|| wrong_state("the decision has no thread"))
}

/// The answer to a question, as Claude reads it.
fn said(decision: &Decision, answer: &Answer) -> Result<String, Refusal> {
    if decision.question().is_none() || !matches!(answer, Answer::Choose { .. }) {
        return Err(Refusal::new(RefusalCode::Invalid, "this answer does not fit the question"));
    }
    let words = decision.words(answer);
    if words.is_empty() { Err(Refusal::new(RefusalCode::Invalid, "the answer is empty")) } else { Ok(words) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    /// A thread that ended its turn `t`, where the user answered "Memory" to a question.
    struct Play {
        state: State,
        ids: IdGen,
        now: Timestamp,
    }

    impl Play {
        fn new() -> (Self, Decision) {
            let mut state = State::default();
            let thread = fixtures::thread("a");
            let kind = DecisionKind::Question {
                text: "Which cache?".into(),
                choices: ["Memory", "Disk"].map(|label| Choice { label: label.into(), detail: String::new() }).into(),
                many: false,
            };
            let asked = Decision {
                kind,
                turn: Some("t".into()),
                answer: Some(memory()),
                answered_at: Some(Timestamp(1)),
                ..fixtures::decision("d", &thread)
            };
            state.apply(&Change::Thread(thread));
            (Self { state, ids: IdGen::sequence(), now: Timestamp(1_000) }, asked)
        }

        fn input(&mut self, input: Input) -> Result<Outcome, Refusal> {
            let outcome = decide(&self.state, input, &mut Context { now: self.now, ids: &mut self.ids })?;
            outcome.changes.iter().for_each(|change| self.state.apply(change));
            Ok(outcome)
        }

        fn change(&mut self, asked: &Decision, answer: Answer) -> Result<Outcome, Refusal> {
            self.input(Input::Command(Command::ChangeAnswer { decision: Box::new(asked.clone()), answer }))
        }

        fn held(&mut self) -> Outcome {
            let fact = Fact::AnswerHeld { decision: "d".into(), text: "I change my answer".into() };
            self.input(Input::Fact(fact)).unwrap()
        }
    }

    fn memory() -> Answer {
        Answer::Choose { picked: vec![0], text: None }
    }

    fn disk() -> Answer {
        Answer::Choose { picked: vec![1], text: None }
    }

    fn sent(outcome: &Outcome) -> Vec<&str> {
        let turns = outcome.changes.iter().filter_map(|change| match change {
            Change::Turn(turn) => Some(turn.text.as_str()),
            _ => None,
        });
        turns.collect()
    }

    #[test]
    fn a_new_answer_waits_then_goes_to_claude_and_the_first_one_stays() {
        let (mut play, asked) = Play::new();
        let outcome = play.change(&asked, disk()).unwrap();
        assert!(matches!(&outcome.effects[..], [Effect::HoldAnswer { .. }]));
        assert!(sent(&outcome).is_empty(), "Claude waits for the end of the hold");
        let next = play.state.decisions[&asked.id].next.clone().unwrap();
        assert_eq!(next.answer, disk());
        assert!(play.held().changes.is_empty(), "the time is not over");

        play.now = next.at;
        let outcome = play.held();
        assert_eq!(sent(&outcome).first(), Some(&"I change my answer"));
        let closed = outcome.changes.iter().find_map(|change| match change {
            Change::Decision(decision) => Some(decision.clone()),
            _ => None,
        });
        let closed = closed.unwrap();
        assert_eq!((&closed.answer, closed.next.is_none()), (&Some(disk()), true));
        assert_eq!(closed.before, [PastAnswer { answer: memory(), at: Timestamp(1) }]);
        assert!(play.state.decisions.is_empty(), "the engine forgets it again");
    }

    #[test]
    fn the_user_takes_a_new_answer_back() {
        let (mut play, asked) = Play::new();
        play.change(&asked, disk()).unwrap();
        play.input(Input::Command(Command::KeepAnswer { decision: asked.id.clone() })).unwrap();
        assert!(play.state.decisions.is_empty());
        play.now = Timestamp(1_000_000);
        assert!(play.held().changes.is_empty());
        let late = play.input(Input::Command(Command::KeepAnswer { decision: asked.id.clone() }));
        assert_eq!(late.unwrap_err().code, RefusalCode::Expired);
    }

    #[test]
    fn the_old_answer_given_again_takes_the_new_one_back() {
        let (mut play, asked) = Play::new();
        play.change(&asked, disk()).unwrap();
        play.change(&asked, memory()).unwrap();
        assert!(play.state.decisions.is_empty());
    }

    #[test]
    fn a_change_needs_a_question_and_an_answer() {
        let (mut play, asked) = Play::new();
        let empty = Answer::Choose { picked: Vec::new(), text: Some(" ".into()) };
        assert_eq!(play.change(&asked, empty).unwrap_err().code, RefusalCode::Invalid);
        assert_eq!(play.change(&asked, Answer::Dismiss).unwrap_err().code, RefusalCode::Invalid);
        let open = Decision { answer: None, answered_at: None, ..asked };
        assert_eq!(play.change(&open, disk()).unwrap_err().code, RefusalCode::WrongState);
    }

    #[test]
    fn a_new_start_of_the_engine_gives_the_answer_that_waited() {
        let (mut play, asked) = Play::new();
        play.change(&asked, disk()).unwrap();
        let outcome = play.input(Input::Fact(Fact::EngineStarted)).unwrap();
        assert!(outcome.effects.iter().any(|effect| matches!(effect, Effect::HoldAnswer { .. })));
    }

    #[test]
    fn in_a_work_the_step_that_asked_runs_again() {
        let (mut play, asked) = Play::new();
        let thread = Thread { work: Some("w".into()), ..play.state.threads.values().next().unwrap().clone() };
        let step = |key: &str, state, turn: &str| WorkStep {
            key: key.into(),
            model: StepModel { id: key.into(), name: key.into(), ..StepModel::default() },
            back: None,
            max: 0,
            workers: 0,
            state,
            runs: 1,
            turns: vec![turn.into()],
            notes: Vec::new(),
            before: None,
            sent_by: None,
            result: None,
            started_at: None,
            ended_at: None,
        };
        play.state.apply(&Change::Work(Box::new(Work {
            id: "w".into(),
            workspace: thread.workspace.clone(),
            ticket: "ticket".into(),
            thread: thread.id.clone(),
            note: String::new(),
            steps: vec![step("plan", StepState::Done, "t"), step("code", StepState::Done, "t2")],
            paused: false,
            model: None,
            effort: None,
            then: None,
            log: Vec::new(),
            archived: false,
            started_at: Timestamp(0),
            ended_at: None,
        })));
        play.state.apply(&Change::Thread(thread));
        play.change(&asked, disk()).unwrap();
        play.now = Timestamp(1_000_000);
        play.held();
        let work = &play.state.works[&"w".into()];
        let states: Vec<_> = work.steps.iter().map(|step| step.state).collect();
        assert_eq!(states, [StepState::Running, StepState::Stale]);
        assert_eq!(work.steps[0].turns.len(), 2);
    }
}
