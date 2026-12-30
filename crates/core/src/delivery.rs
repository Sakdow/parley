use crate::*;

impl Draft<'_> {
    pub fn deliver(&mut self, plan: DeliveryPlan) -> Result<(), Refusal> {
        let thread = self.thread(&plan.thread)?;
        if self.running_turn(&thread.id).is_some() {
            return Err(wrong_state("wait for the end of the turn"));
        }
        if self.state.deliveries.values().any(|d| d.thread == thread.id && d.is_sending()) {
            return Err(wrong_state("a delivery runs already"));
        }
        let mut steps = Vec::new();
        for repo in &plan.repos {
            let mut add = |kind, wanted: bool| {
                if wanted {
                    steps.push(DeliveryStep {
                        repo: repo.repo.clone(),
                        kind,
                        state: DeliveryState::Waiting,
                        detail: String::new(),
                        failure: None,
                    });
                }
            };
            add(DeliveryKind::Commit, repo.commit.is_some());
            let sends = repo.push || repo.pull.is_some();
            add(DeliveryKind::Push, sends);
            add(DeliveryKind::Pull, repo.pull.is_some() && !repo.push);
            add(DeliveryKind::Parent, repo.parent.is_some());
            add(DeliveryKind::Follow, plan.follow && sends);
        }
        if steps.is_empty() {
            return Err(Refusal::new(RefusalCode::Invalid, "choose a step"));
        }
        let delivery = Delivery { id: self.id(), thread: thread.id, steps, at: self.now };
        self.run(Effect::Deliver { delivery: delivery.id.clone(), plan });
        self.put(Change::Delivery(delivery));
        Ok(())
    }

    pub fn delivery_moved(
        &mut self,
        id: &DeliveryId,
        step: u32,
        state: DeliveryState,
        (detail, failure): (String, Option<DeliveryFailure>),
    ) -> Result<(), Refusal> {
        let mut delivery = self
            .state
            .deliveries
            .get(id)
            .cloned()
            .ok_or_else(|| Refusal::new(RefusalCode::NotFound, "the delivery does not exist"))?;
        // The end of the checks says nothing about the files, and the user can have shipped again since.
        let is_follow = delivery.steps.get(step as usize).is_some_and(|s| s.kind == DeliveryKind::Follow);
        if let Some(step) = delivery.steps.get_mut(step as usize) {
            step.state = state;
            step.failure = failure;
            if !detail.is_empty() {
                step.detail = detail;
            }
        }
        let sent =
            delivery.steps.iter().filter(|s| s.kind != DeliveryKind::Follow).all(|s| s.state == DeliveryState::Done);
        let opened = delivery
            .steps
            .get(step as usize)
            .filter(|s| s.kind == DeliveryKind::Pull && s.state == DeliveryState::Done);
        let opened = opened
            .and_then(|s| self.state.pulls.values().find(|pull| pull.url == s.detail))
            .map(|pull| pull.id.clone());
        if let Ok(mut thread) = self.thread(&delivery.thread) {
            let shipped = sent && !is_follow && matches!(thread.activity, Activity::ReadyToShip { .. });
            if shipped {
                (thread.activity, thread.updated_at) = (Activity::Shipped, self.now);
            }
            if shipped || opened.is_some() {
                thread.delivered = opened.clone().or(thread.delivered);
                self.put(Change::Thread(thread));
            }
        }
        self.put(Change::Delivery(delivery.clone()));
        if is_follow {
            return Ok(());
        }
        self.work_shipped(&delivery, opened)
    }

    /// The engine stopped in the middle of a step. A second run of a push or of a commit is for the user.
    pub fn fail_deliveries(&mut self) {
        let open: Vec<Delivery> = self.state.deliveries.values().filter(|d| d.is_open()).cloned().collect();
        for mut delivery in open {
            for step in &mut delivery.steps {
                let (reason, failure) = match step.state {
                    DeliveryState::Running => ("the engine stopped during this step", DeliveryFailure::EngineStopped),
                    DeliveryState::Waiting => ("not started", DeliveryFailure::NotStarted),
                    _ => continue,
                };
                step.state = DeliveryState::Failed { reason: reason.into() };
                step.failure = Some(failure);
            }
            self.put(Change::Delivery(delivery));
        }
    }
}
