use crate::*;

pub use protocol::PLAN_DONE;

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
            (DecisionKind::Question { choices, .. }, Answer::Choose { picked, text }) => {
                let mut words: Vec<String> =
                    picked.iter().filter_map(|i| choices.get(*i as usize)).map(|c| c.label.clone()).collect();
                words.extend(text.clone().filter(|t| !t.trim().is_empty()));
                if words.is_empty() {
                    return Err(Refusal::new(RefusalCode::Invalid, "the answer is empty"));
                }
                self.reply(&decision, words.join(", "))?;
            }
            (DecisionKind::Question { .. }, Answer::Dismiss) => {
                self.reply(&decision, "The user does not answer this question. Use your judgment.".into())?;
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
        let id = thread_of(decision)?;
        let waits = decision.turn.is_some() && self.running_turn(&id).map(|t| t.id) == decision.turn;
        if waits {
            self.run(Effect::AnswerTool { call: decision.id.as_str().into(), reply: ToolReply::Text(words) });
            return Ok(());
        }
        let DecisionKind::Question { text, .. } = &decision.kind else { return Ok(()) };
        let thread = self.thread(&id)?;
        let turn = self.id();
        let message = format!("{text}\n\n{words}");
        self.start_turn(thread, turn, Origin::You, message, Vec::new(), SendWhen::Now)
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
