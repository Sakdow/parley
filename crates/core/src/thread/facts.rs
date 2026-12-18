//! What Claude says about a thread: its session, its texts, its tools and the end of its turns.

use super::at_work;
use crate::*;

impl Draft<'_> {
    pub(super) fn claude(&mut self, id: &ThreadId, fact: ClaudeFact) -> Result<(), Refusal> {
        let launches = matches!(
            fact,
            ClaudeFact::ToolStart { verb: ToolVerb::Agent, .. }
                | ClaudeFact::ToolEnd { .. }
                | ClaudeFact::Backgrounded { .. }
                | ClaudeFact::TaskEnd { .. }
                | ClaudeFact::TurnEnd { .. }
                | ClaudeFact::Exited { .. }
        );
        self.claude_fact(id, fact)?;
        if launches { self.settle_launched(id) } else { Ok(()) }
    }

    #[expect(clippy::too_many_lines, reason = "one arm for each fact")]
    fn claude_fact(&mut self, id: &ThreadId, fact: ClaudeFact) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        let turn = self.running_turn(id);
        match fact {
            ClaudeFact::Ready(session) => {
                if thread.session.as_deref() != Some(&session.session) {
                    self.put(Change::Thread(Thread { session: Some(session.session), ..thread }));
                }
            }
            ClaudeFact::Took { turn: next } => {
                let Ok(next) = self.turn(&next) else { return Ok(()) };
                if next.state == TurnState::Queued {
                    self.join(thread, turn, next);
                }
            }
            ClaudeFact::Dropped { turn } => {
                let Ok(turn) = self.turn(&turn) else { return Ok(()) };
                if turn.state == TurnState::Queued {
                    self.put(Change::Turn(Turn { state: TurnState::Stopped, ended_at: Some(self.now), ..turn }));
                }
            }
            ClaudeFact::Woke => {
                if self.open_turns(id).iter().all(|turn| !turn.sent) {
                    let turn = self.new_turn(id, Origin::Background);
                    self.run(Effect::Checkpoint { thread: id.clone(), turn: turn.id.clone() });
                    self.put(Change::Turn(Turn { state: TurnState::Running, sent: true, ended_at: None, ..turn }));
                    self.put(Change::Thread(at_work(thread)));
                    self.settle_status(id)?;
                }
            }
            ClaudeFact::Text { text, parent } => {
                if let Some(turn) = turn.or_else(|| self.last_turn(id).filter(|_| parent.is_some())) {
                    self.add_step(&turn, StepBody::Say { text, parent });
                }
            }
            ClaudeFact::Thinking { text, parent } => {
                if let Some(turn) = turn.or_else(|| self.last_turn(id).filter(|_| parent.is_some())) {
                    self.add_step(&turn, StepBody::Think { text, parent });
                }
            }
            ClaudeFact::ToolStart { call, name, verb, target, input, parent } => {
                let Some(turn) = turn.or_else(|| self.last_turn(id).filter(|_| parent.is_some())) else {
                    return Ok(());
                };
                let activity = self.activity_of(verb, &target, &thread);
                self.add_step(
                    &turn,
                    StepBody::Tool(ToolStep {
                        call,
                        name,
                        verb,
                        target,
                        input,
                        output: None,
                        state: ToolState::Running,
                        ended_at: None,
                        parent,
                        cause: None,
                        background: false,
                    }),
                );
                if thread.activity != activity && turn.state.is_open() {
                    self.put(Change::Thread(Thread { activity, ..thread }));
                }
            }
            ClaudeFact::ToolEnd { call, output, state } => {
                if let Some(step) = self.open_call(id, &call) {
                    self.end_call(step, Some(output), state);
                }
            }
            ClaudeFact::Backgrounded { call } => {
                if let Some(step) = self.open_call(id, &call)
                    && let StepBody::Tool(tool) = &step.body
                {
                    let tool = ToolStep { background: true, ..tool.clone() };
                    self.put(Change::Step(Step { body: StepBody::Tool(tool), ..step }));
                }
            }
            // Claude Code also tells the end of the calls that do not go on in the background. Their result ends them.
            ClaudeFact::TaskEnd { call, state, summary } => {
                if let Some(step) = self.open_call(id, &call)
                    && matches!(&step.body, StepBody::Tool(tool) if tool.background)
                {
                    self.end_call(step, Some(summary), state);
                }
            }
            ClaudeFact::SkillCause { call, cause } => {
                if let Some(step) = self.open_call(id, &call)
                    && let StepBody::Tool(tool) = &step.body
                {
                    let tool = ToolStep { cause: Some(cause), ..tool.clone() };
                    self.put(Change::Step(Step { body: StepBody::Tool(tool), ..step }));
                }
            }
            ClaudeFact::Permission { call, tool, verb, target, input, rule } => {
                let kind = DecisionKind::Permission { call, tool, verb, target, input, rule };
                self.ask(thread.workspace.clone(), Some(id.clone()), turn.map(|t| t.id), kind);
            }
            ClaudeFact::PermissionWithdrawn { call } => {
                let open = self.open_decisions(id);
                for decision in open {
                    if matches!(&decision.kind, DecisionKind::Permission { call: c, .. } if *c == call) {
                        self.put(Change::Decision(Decision { expired: true, ..decision }));
                    }
                }
                self.settle_status(id)?;
            }
            ClaudeFact::TurnEnd { usage, stopped, error, alone } => {
                let Some(turn) = turn.filter(|turn| !alone || turn.origin == Origin::Background) else {
                    return Ok(());
                };
                let state = match error {
                    Some(reason) => TurnState::Failed { reason },
                    None if stopped => TurnState::Stopped,
                    None => TurnState::Done,
                };
                self.end_turn(thread, turn, state, Some(usage))?;
            }
            ClaudeFact::NotSent { turn, refusal } => {
                let Ok(turn) = self.turn(&turn) else { return Ok(()) };
                match turn.state {
                    TurnState::Running => {
                        let state = TurnState::Failed { reason: TurnFailure::NotSent(refusal.clone()).to_string() };
                        let turn = Turn { failure: Some(TurnFailure::NotSent(refusal)), ..turn };
                        self.end_turn(thread, turn, state, None)?;
                    }
                    TurnState::Queued => {
                        self.put(Change::Turn(Turn { state: TurnState::Stopped, ended_at: Some(self.now), ..turn }));
                    }
                    _ => {}
                }
            }
            ClaudeFact::Fill(fill) => {
                if thread.fill != Some(fill) {
                    self.put(Change::Thread(Thread { fill: Some(fill), ..thread }));
                }
            }
            ClaudeFact::Unknown { kind, json } => {
                if let Some(turn) = turn {
                    self.add_step(&turn, StepBody::Raw { kind, json });
                }
            }
            ClaudeFact::Exited { code, detail, memory } => {
                for turn in self.open_turns(id).into_iter().filter(|t| t.sent && t.state == TurnState::Queued) {
                    self.put(Change::Turn(Turn { sent: false, ..turn }));
                }
                let Some(mut turn) = turn else {
                    self.end_calls(id, |_| true);
                    self.expire_permissions(id);
                    return self.start_next(id);
                };
                turn.failure = match (memory, code) {
                    (Some(stop), _) => Some(TurnFailure::Memory(stop)),
                    (None, Some(0) | None) => None,
                    (None, Some(code)) => Some(TurnFailure::Ended { code, detail }),
                };
                let state = match &turn.failure {
                    Some(failure) => TurnState::Failed { reason: failure.to_string() },
                    None => TurnState::Interrupted,
                };
                self.end_calls(id, |tool| tool.background);
                self.end_turn(thread, turn, state, None)?;
            }
        }
        Ok(())
    }

    /// Counts the subagents and the background commands of the thread that work now.
    fn settle_launched(&mut self, id: &ThreadId) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        let mut open: std::collections::BTreeMap<&StepId, &Step> =
            self.state.calls.iter().filter(|(_, step)| &step.thread == id).collect();
        for change in &self.out.changes {
            if let Change::Step(step) = change
                && &step.thread == id
            {
                match &step.body {
                    StepBody::Tool(tool) if tool.state == ToolState::Running => open.insert(&step.id, step),
                    _ => open.remove(&step.id),
                };
            }
        }
        let launched = open.values().filter(|step| matches!(&step.body, StepBody::Tool(tool) if tool.launches()));
        let launched = u32::try_from(launched.count()).unwrap_or(u32::MAX);
        if thread.launched != launched {
            self.put(Change::Thread(Thread { launched, ..thread }));
        }
        Ok(())
    }

    fn activity_of(&self, verb: ToolVerb, target: &str, thread: &Thread) -> Activity {
        let same = |old: &Activity| match (old, verb) {
            (Activity::Reading { files }, ToolVerb::Read) => Some(*files),
            (Activity::Editing { files }, ToolVerb::Edit | ToolVerb::Write) => Some(*files),
            _ => None,
        };
        let files = same(&thread.activity).unwrap_or(0) + 1;
        match verb {
            ToolVerb::Read => Activity::Reading { files },
            ToolVerb::Edit | ToolVerb::Write => Activity::Editing { files },
            ToolVerb::Run => Activity::Running { command: target.chars().take(80).collect() },
            ToolVerb::Search | ToolVerb::Fetch => Activity::Searching,
            ToolVerb::App => thread.activity.clone(),
            _ => Activity::Using { tool: target.into() },
        }
    }
}
