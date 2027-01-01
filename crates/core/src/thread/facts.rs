//! What Claude says about a thread: its session, its texts, its tools and the end of its turns.

use super::at_work;
use crate::*;

/// The subagents that a thread remembers, so that a message to one of them finds it.
const HELPERS: usize = 50;

impl Draft<'_> {
    pub(super) fn agent(&mut self, id: &ThreadId, fact: AgentFact) -> Result<(), Refusal> {
        let launches = matches!(
            fact,
            AgentFact::ToolStart { verb: ToolVerb::Agent, .. }
                | AgentFact::ToolEnd { .. }
                | AgentFact::Backgrounded { .. }
                | AgentFact::TaskEnd { .. }
                | AgentFact::TurnEnd { .. }
                | AgentFact::Unread { .. }
                | AgentFact::Exited { .. }
        );
        self.agent_fact(id, fact)?;
        if launches { self.settle_launched(id) } else { Ok(()) }
    }

    /// The session of a thread speaks only of the turns of its thread.
    fn own_turn(&self, thread: &ThreadId, turn: &TurnId) -> Option<Turn> {
        self.turn(turn).ok().filter(|turn| &turn.thread == thread)
    }

    #[expect(clippy::too_many_lines, reason = "one arm for each fact")]
    fn agent_fact(&mut self, id: &ThreadId, fact: AgentFact) -> Result<(), Refusal> {
        let thread = self.thread(id)?;
        let turn = self.running_turn(id);
        match fact {
            AgentFact::Ready(session) => {
                // The process took the point where the conversation resumes, so the next start does not cut again.
                if thread.session.as_deref() != Some(&session.session) || thread.resume_at.is_some() {
                    self.put(Change::Thread(Thread { session: Some(session.session), resume_at: None, ..thread }));
                }
            }
            AgentFact::Took { turn: next, after } => {
                let Some(next) = self.own_turn(id, &next) else { return Ok(()) };
                if next.state == TurnState::Queued {
                    // The conversation can go back to the end of the turn that this message ends.
                    self.join(thread, turn.map(|turn| Turn { reply: after, ..turn }), next);
                }
            }
            AgentFact::Dropped { turn } => {
                let Some(turn) = self.own_turn(id, &turn) else { return Ok(()) };
                if turn.state == TurnState::Queued {
                    self.put(Change::Turn(Turn {
                        state: TurnState::Stopped,
                        sent: false,
                        ended_at: Some(self.now),
                        ..turn
                    }));
                }
            }
            AgentFact::Unread { turn } => {
                if let Some(turn) = self.own_turn(id, &turn).filter(|turn| turn.state == TurnState::Running) {
                    self.unread(thread, turn)?;
                }
            }
            AgentFact::Compacted => {
                if let Some(turn) = turn {
                    self.put(Change::Turn(Turn { summarized: true, ..turn }));
                }
            }
            AgentFact::Woke => {
                if self.open_turns(id).iter().all(|turn| !turn.sent) {
                    let turn = self.new_turn(id, Origin::Background);
                    self.run(Effect::Checkpoint { thread: id.clone(), turn: turn.id.clone() });
                    self.turn_joins_step(id, &turn.id);
                    let turn = self.leaves(turn);
                    self.put(Change::Turn(Turn { state: TurnState::Running, sent: true, ended_at: None, ..turn }));
                    self.put(Change::Thread(at_work(thread)));
                    self.settle_status(id)?;
                }
            }
            AgentFact::Prompted { text } => {
                let turn = self.new_turn(id, Origin::Remote);
                self.turn_joins_step(id, &turn.id);
                let turn = self.leaves(turn);
                self.put(Change::Turn(Turn { text, state: TurnState::Queued, sent: true, ended_at: None, ..turn }));
            }
            // A late answer does not turn on what the user turned off.
            AgentFact::Remote(remote) if thread.remote.is_off() && remote != Remote::Off => {}
            AgentFact::Remote(remote) => self.put(Change::Thread(Thread { remote, ..thread })),
            AgentFact::Text { text, parent } => {
                if let Some(turn) = turn.or_else(|| self.last_turn(id).filter(|_| parent.is_some())) {
                    self.add_step(&turn, StepBody::Say { text, parent });
                }
            }
            AgentFact::Thinking { text, parent } => {
                if let Some(turn) = turn.or_else(|| self.last_turn(id).filter(|_| parent.is_some())) {
                    self.add_step(&turn, StepBody::Think { text, parent });
                }
            }
            AgentFact::Draft { tool } => {
                let writes = matches!(tool.as_str(), "Write" | "Edit" | "MultiEdit" | "NotebookEdit");
                let is_new = thread.activity != Activity::Editing { files: 0 };
                if writes && is_new && turn.is_some_and(|turn| turn.state.is_open()) {
                    self.put(Change::Thread(Thread { activity: Activity::Editing { files: 0 }, ..thread }));
                }
            }
            AgentFact::ToolStart { call, name, verb, target, input, parent } => {
                let Some(turn) = turn.or_else(|| self.last_turn(id).filter(|_| parent.is_some())) else {
                    return Ok(());
                };
                let to = input.get("to").and_then(serde_json::Value::as_str).filter(|_| name == TO_AGENT);
                let helper = to.and_then(|to| thread.helpers.iter().rfind(|one| one.id == to || one.name == to));
                let (target, resumes) = match helper {
                    Some(helper) => (helper.name.clone(), Some(helper.call.clone())),
                    None => (target, None),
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
                        stopped: false,
                        resumes,
                    }),
                );
                if thread.activity != activity && turn.state.is_open() {
                    self.put(Change::Thread(Thread { activity, ..thread }));
                }
            }
            AgentFact::ToolEnd { call, output, state } => {
                if let Some(step) = self.open_call(id, &call) {
                    let agent = agent_of(&step);
                    self.end_call(step, Some(output), state);
                    if let Some(agent) = agent.filter(|_| state == ToolState::Done) {
                        self.pass_posts(id, &agent)?;
                    }
                }
            }
            AgentFact::Task { call, task } => {
                let step = self.open_call(id, &call);
                let is_known = thread.helpers.iter().any(|helper| helper.id == task);
                if let Some(StepBody::Tool(tool)) = step.map(|step| step.body)
                    && tool.verb == ToolVerb::Agent
                    && tool.name != TO_AGENT
                    && !is_known
                {
                    let mut helpers = thread.helpers.clone();
                    helpers.push(Helper { id: task, call, name: tool.target });
                    helpers.drain(..helpers.len().saturating_sub(HELPERS));
                    self.put(Change::Thread(Thread { helpers, ..thread }));
                }
            }
            AgentFact::Backgrounded { call } => {
                if let Some(step) = self.open_call(id, &call)
                    && let StepBody::Tool(tool) = &step.body
                {
                    let tool = ToolStep { background: true, ..tool.clone() };
                    self.put(Change::Step(Step { body: StepBody::Tool(tool), ..step }));
                }
            }
            // Claude Code also tells the end of the calls that do not go on in the background. Their result ends them.
            AgentFact::TaskEnd { call, state, summary } => {
                if let Some(step) = self.open_call(id, &call)
                    && matches!(&step.body, StepBody::Tool(tool) if tool.background)
                {
                    let agent = agent_of(&step);
                    self.end_call(step, Some(summary), state);
                    if let Some(agent) = agent.filter(|_| state == ToolState::Done) {
                        self.pass_posts(id, &agent)?;
                    }
                }
            }
            AgentFact::SkillCause { call, cause } => {
                if let Some(step) = self.open_call(id, &call)
                    && let StepBody::Tool(tool) = &step.body
                {
                    let tool = ToolStep { cause: Some(cause), ..tool.clone() };
                    self.put(Change::Step(Step { body: StepBody::Tool(tool), ..step }));
                }
            }
            AgentFact::Permission { call, tool, verb, target, input, rule } => {
                let kind = DecisionKind::Permission { call, tool, verb, target, input, rule };
                self.ask(thread.workspace.clone(), Some(id.clone()), turn.map(|t| t.id), kind);
            }
            AgentFact::Hook { event } => {
                let activity = match event {
                    Some(event) => Activity::Hook { event },
                    None if matches!(thread.activity, Activity::Hook { .. }) => Activity::Thinking,
                    None => return Ok(()),
                };
                if turn.is_some_and(|turn| turn.state.is_open()) && thread.activity != activity {
                    self.put(Change::Thread(Thread { activity, ..thread }));
                }
            }
            AgentFact::PermissionWithdrawn { call } => {
                let open = self.open_decisions(id);
                for decision in open {
                    if matches!(&decision.kind, DecisionKind::Permission { call: c, .. } if *c == call) {
                        self.put(Change::Decision(Decision { expired: true, ..decision }));
                    }
                }
                self.settle_status(id)?;
            }
            AgentFact::TurnEnd { usage, stopped, error, alone, reply } => {
                let Some(turn) = turn.filter(|turn| !alone || turn.origin == Origin::Background) else {
                    return Ok(());
                };
                let turn = Turn { reply: reply.or(turn.reply), ..turn };
                let state = match error {
                    // The end of the limit starts nothing that the user stopped.
                    Some(reason) if !stopped || reason != LIMIT_REACHED => TurnState::Failed { reason },
                    None if !stopped => TurnState::Done,
                    _ => TurnState::Stopped,
                };
                self.end_turn(thread, turn, state, Some(usage))?;
            }
            AgentFact::Limited { until } => self.wait_for_limit(thread, until),
            AgentFact::NotSent { turn, refusal } => {
                let Some(turn) = self.own_turn(id, &turn) else { return Ok(()) };
                match turn.state {
                    TurnState::Running => {
                        let state = TurnState::Failed { reason: TurnFailure::NotSent(refusal.clone()).to_string() };
                        let turn = Turn { failure: Some(TurnFailure::NotSent(refusal)), ..turn };
                        self.end_turn(thread, turn, state, None)?;
                    }
                    TurnState::Queued => {
                        let (state, failure) = (TurnState::Stopped, Some(TurnFailure::NotSent(refusal)));
                        self.put(Change::Turn(Turn { state, sent: false, failure, ended_at: Some(self.now), ..turn }));
                        if self.running_turn(id).is_none() {
                            if thread.status == ThreadStatus::Working {
                                let (status, activity) = (ThreadStatus::Idle, Activity::Quiet);
                                self.put(Change::Thread(Thread { status, activity, ..thread }));
                                self.start_next(id)?;
                            }
                            self.review_turn_ended(id, false)?;
                            self.work_turn_ended(id, false)?;
                            self.settle_status(id)?;
                        }
                    }
                    _ => {}
                }
            }
            AgentFact::Fill(fill) => {
                if thread.fill != Some(fill) {
                    self.put(Change::Thread(Thread { fill: Some(fill), ..thread }));
                }
            }
            AgentFact::Unknown { kind, json } => {
                if let Some(turn) = turn {
                    self.add_step(&turn, StepBody::Raw { kind, json });
                }
            }
            AgentFact::Exited { code, detail, memory, stopped } => {
                let thread = match thread.remote {
                    Remote::Off => thread,
                    _ => {
                        let error = "Claude Code stopped, so the link ended".to_owned();
                        let thread = Thread { remote: Remote::Failed { error }, ..thread };
                        self.put(Change::Thread(thread.clone()));
                        thread
                    }
                };
                for turn in self.open_turns(id).into_iter().filter(|t| t.sent && t.state == TurnState::Queued) {
                    self.put(Change::Turn(Turn { sent: false, ..turn }));
                }
                let Some(mut turn) = turn else {
                    let waited = self.agents_work(id);
                    self.end_calls(id, |_| true);
                    self.expire_permissions(id);
                    self.start_next(id)?;
                    if waited {
                        self.review_turn_ended(id, false)?;
                        self.work_turn_ended(id, false)?;
                    }
                    return self.study_ended(id);
                };
                if stopped {
                    self.end_calls(id, |tool| tool.background);
                    if self.is_unread(&turn) {
                        self.unread(thread, turn)?;
                    } else {
                        self.end_turn(thread, turn, TurnState::Stopped, None)?;
                    }
                    // A step or a message that came after the stop starts a new process.
                    return if self.running_turn(id).is_none() { self.start_next(id) } else { Ok(()) };
                }
                turn.failure = match (memory, code) {
                    (Some(stop), _) => Some(TurnFailure::Memory(stop)),
                    (None, Some(0) | None) => None,
                    (None, Some(code)) => Some(TurnFailure::Ended { code, detail }),
                };
                let is_fault = turn.failure.is_some();
                if self.is_unread(&turn) {
                    let why = turn.failure.as_ref().map(ToString::to_string);
                    let why = why.unwrap_or_else(|| "Claude Code stopped before it read the message".into());
                    turn.failure = Some(TurnFailure::NotSent(Refusal::new(RefusalCode::Failed, why)));
                }
                let state = match &turn.failure {
                    Some(failure) if is_fault => TurnState::Failed { reason: failure.to_string() },
                    _ => TurnState::Interrupted,
                };
                self.end_calls(id, |tool| tool.background);
                let ended = turn.id.clone();
                self.end_turn(thread, turn, state, None)?;
                let ended = self.cut(self.turn(&ended)?);
                self.put(Change::Turn(ended));
            }
        }
        Ok(())
    }

    /// Counts the subagents and the background commands of the thread that work now, and names the subagents.
    pub fn settle_launched(&mut self, id: &ThreadId) -> Result<(), Refusal> {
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
        let launches: Vec<&ToolStep> = open
            .values()
            .filter_map(|step| match &step.body {
                StepBody::Tool(tool) if tool.launches() => Some(tool),
                _ => None,
            })
            .collect();
        let launched = u32::try_from(launches.len()).unwrap_or(u32::MAX);
        let agents: Vec<String> =
            launches.iter().filter(|tool| tool.verb == ToolVerb::Agent).map(|tool| tool.target.clone()).collect();
        if thread.launched != launched || thread.agents != agents {
            self.put(Change::Thread(Thread { launched, agents, ..thread }));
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
            ToolVerb::Run => Activity::Running { command: gist(target).chars().take(80).collect() },
            ToolVerb::Search | ToolVerb::Fetch => Activity::Searching,
            ToolVerb::App => thread.activity.clone(),
            _ => Activity::Using { tool: target.into() },
        }
    }
}

/// The subagent that works until the end of this call.
fn agent_of(step: &Step) -> Option<String> {
    match &step.body {
        StepBody::Tool(tool) if tool.launches() => Some(tool.agent().to_owned()),
        _ => None,
    }
}
