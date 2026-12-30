//! The steps that a work still has: the user or Claude chooses them.

use crate::{tools::StepChoice, *};

impl Draft<'_> {
    pub(super) fn plan_steps(&mut self, id: &WorkId, steps: Vec<PlannedStep>) -> Result<(), Refusal> {
        let mut work = self.work(id)?;
        // The user reopens a work that they ended. A step after the last one starts at once.
        let is_left = work.is_left();
        work.steps.retain(|step| step.state != StepState::Waiting);
        let new = arranged(&work.steps, steps);
        work.steps.extend(new);
        // The process learns the profiles of the steps when it starts.
        self.run(Effect::Reconfigure { thread: work.thread.clone() });
        let is_busy = |step: &WorkStep| matches!(step.state, StepState::Running | StepState::Asks | StepState::Stopped);
        if is_left || work.then.is_some() || work.steps.iter().any(is_busy) {
            self.keep_work(work);
            return Ok(());
        }
        self.advance(work, String::new())
    }

    pub(super) fn chosen(&self, choices: Vec<StepChoice>) -> Result<Vec<PlannedStep>, Refusal> {
        let crew = self.settings().crew;
        let known: Vec<StepModel> = crew.steps().into_iter().filter(|step| step.gives != Gives::Steps).collect();
        let planned = |choice: StepChoice| {
            let model = known.iter().find(|step| step.id == choice.step.trim()).cloned().ok_or_else(|| {
                let ids: Vec<String> = known.iter().map(|step| format!("`{}`", step.id)).collect();
                let detail = format!("no step has the id `{}`. The ids are {}", choice.step, ids.join(", "));
                Refusal::new(RefusalCode::Invalid, detail)
            })?;
            let back = (model.gives == Gives::Problems).then(|| "code".to_string());
            Ok(PlannedStep {
                model: StepModel { stop: choice.stop, ..model },
                back,
                max: 0,
                workers: 0,
                notes: Vec::new(),
            })
        };
        choices.into_iter().map(planned).collect()
    }
}

/// The choice of Claude takes the place of the steps that still have to run. A step that ran before keeps its results
/// and its conversation. A step that the choice leaves out goes. It stays only with a pull request, or with words of
/// the user that Claude did not read.
pub(super) fn choose(work: &mut Work, chosen: Vec<PlannedStep>) {
    let has_to_run = |step: &WorkStep| matches!(step.state, StepState::Waiting | StepState::Stale);
    let (mut left, mut steps): (Vec<_>, Vec<_>) = std::mem::take(&mut work.steps).into_iter().partition(has_to_run);
    let mut chosen_steps = Vec::new();
    for planned in chosen {
        match left.iter().position(|step| step.model.id == planned.model.id) {
            Some(at) => chosen_steps.push(WorkStep { model: planned.model, ..left.remove(at) }),
            None => {
                let known: Vec<_> = steps.iter().chain(&left).chain(&chosen_steps).cloned().collect();
                chosen_steps.extend(arranged(&known, vec![planned]));
            }
        }
    }
    let has_pulls = |step: &WorkStep| step.shown().is_some_and(|result| !result.pulls.is_empty());
    let (shipped, left): (Vec<_>, Vec<_>) = left.into_iter().partition(has_pulls);
    steps.extend(shipped.into_iter().map(|step| WorkStep { state: StepState::Done, ..step }));
    steps.extend(chosen_steps);
    steps.extend(left.into_iter().filter(|step| !step.notes.is_empty()));
    work.steps = steps;
}

/// The steps after the ones that started. Each one gets a key that is alone in the work.
pub(super) fn arranged(before: &[WorkStep], planned: Vec<PlannedStep>) -> Vec<WorkStep> {
    let mut steps: Vec<WorkStep> = Vec::new();
    for PlannedStep { model, back, max, workers, notes } in planned {
        let known = || before.iter().chain(&steps);
        let same = known().filter(|step| step.model.id == model.id).count();
        let key = if same == 0 { model.id.clone() } else { format!("{}-{}", model.id, same + 1) };
        let back = back.and_then(|back| known().rfind(|step| step.model.id == back).map(|step| step.key.clone()));
        steps.push(WorkStep {
            key,
            model,
            back,
            max,
            workers,
            state: StepState::Waiting,
            runs: 0,
            notes,
            turns: Vec::new(),
            result: None,
            before: None,
            sent_by: None,
            started_at: None,
            ended_at: None,
        });
    }
    steps
}
