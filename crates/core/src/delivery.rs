use crate::*;

impl Draft<'_> {
    pub fn deliver(&mut self, plan: DeliveryPlan) -> Result<(), Refusal> {
        let thread = self.thread(&plan.thread)?;
        if self.running_turn(&thread.id).is_some() {
            return Err(wrong_state("wait for the end of the turn"));
        }
        if self.state.deliveries.values().any(|d| d.thread == thread.id && d.is_open()) {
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
            add(DeliveryKind::Pull, repo.pull.is_some());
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
        if let Some(step) = delivery.steps.get_mut(step as usize) {
            step.state = state;
            step.failure = failure;
            if !detail.is_empty() {
                step.detail = detail;
            }
        }
        let sent =
            delivery.steps.iter().filter(|s| s.kind != DeliveryKind::Follow).all(|s| s.state == DeliveryState::Done);
        if sent
            && let Ok(thread) = self.thread(&delivery.thread)
            && matches!(thread.activity, Activity::ReadyToShip { .. })
        {
            self.put(Change::Thread(Thread { activity: Activity::Shipped, updated_at: self.now, ..thread }));
        }
        self.put(Change::Delivery(delivery));
        Ok(())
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
