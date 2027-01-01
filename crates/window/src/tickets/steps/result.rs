//! What a step gave, beside its conversation. The kind of the step decides how it looks.

use super::{StepsView, pull, say};
use crate::{client::Ask as _, crew, go, go::Target, reviews::act, words};
use protocol::{
    CheckState, CheckpointId, Checks, Command, Gives, Plan, Pull, PullState, ReviewerState, StepResult, StepState,
    StepTest, TestRun, Work, WorkStep,
};
use ui::{OpenPath, pixel::TestFacts, prelude::*};

/// A run that ended before this time does not come on the page: it was there. In milliseconds.
const FRESH: i64 = 2_000;

impl StepsView {
    pub(super) fn result(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(step) = self.at(cx).cloned() else {
            return result_none("no-step", "This work has no step. Add one with +.", cx).into_any_element();
        };
        if step.state == StepState::Waiting {
            return self.later(&step, window, cx);
        }
        let agent = crew::doer(&step.model, self.shown(cx).map(|work| &work.workspace), cx).name;
        let is_running = step.state == StepState::Running;
        let is_held = self.shown(cx).is_some_and(|work| say::is_held(work, &step, cx));
        let Some(result) = step.shown().cloned() else {
            let text = match step.state {
                StepState::Running if is_held => format!("{agent} waits for your answer."),
                StepState::Running => format!("{agent} is at it. The result comes here."),
                StepState::Stopped => "Claude stopped before its result.".into(),
                _ => "This step gave nothing to read.".into(),
            };
            // The files show while Claude writes them.
            return match (step.model.gives, &self.code) {
                (Gives::Code, Some(code)) if code.changes.read(cx).size().0 > 0 => self.code(&step, cx),
                _ => result_none("no-result", text, cx).into_any_element(),
            };
        };
        let band = match step.state {
            StepState::Stale => Some("From before the change. Claude does this step again."),
            _ if is_running && step.result.is_none() => Some("The version before. Claude does this step again now."),
            _ => None,
        };
        let band = band.map(|text| old_band("old-result", text, cx).into_any_element());
        let page = match step.model.gives {
            Gives::Code => self.code(&step, cx),
            Gives::Plan => self.plan(&step, &result, cx),
            Gives::Tests => self.tests(&step, &result, cx),
            Gives::Problems => problems(&step, &result, cx),
            Gives::Pulls => self.pulls(&result, cx),
            Gives::Page | Gives::Steps | Gives::Nothing => page(&step, &result, cx),
        };
        work_column(band, page).into_any_element()
    }

    fn plan(&self, step: &WorkStep, result: &StepResult, cx: &mut Context<Self>) -> AnyElement {
        let time = |at| words::time(at, cx.zone());
        let is_over = self.shown(cx).is_some_and(Work::is_done);
        let note = match (step.state, step.ended_at) {
            (StepState::Asks, _) if !is_over => "Comment on a line, or go on.".to_string(),
            (StepState::Done, Some(at)) if step.model.stop => format!("You accepted it at {}", time(at)),
            _ => written(step, result, cx),
        };
        let mut parts = vec![result_note(note, cx).into_any_element()];
        let goals = (!result.criteria.is_empty()).then(|| {
            let points = result.criteria.iter().map(|point| check_line(false, point.clone(), cx));
            let label = result.criteria.join(". ");
            let points = plain_rows(points).id("plan-criteria").test_support().aria_label(label);
            [result_title("It is done when", None, cx).into_any_element(), points.into_any_element()]
        });
        let Some(plan) = Plan::read(&result.text) else {
            parts.push(text("plan-text", &result.text, cx));
            parts.extend(goals.into_iter().flatten());
            return result_page("step-result", parts).into_any_element();
        };
        if !plan.before.is_empty() {
            parts.push(text("plan-before", &plan.before, cx));
        }
        for (index, line) in plan.lines.iter().enumerate() {
            let at = index + 1;
            let write = Button::icon(("plan-comment", at), Icon::Message, "Comment on this line").quiet().small();
            let write = write.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let composer = this.thread.read(cx).composer.clone();
                composer.update(cx, |composer, cx| composer.quote(&format!("Step {at} of the plan: "), window, cx));
            }));
            parts.push(plan_step(at, line.text.clone(), &line.files, write, cx).into_any_element());
        }
        if !plan.after.is_empty() {
            parts.push(text("plan-after", &plan.after, cx));
        }
        parts.extend(goals.into_iter().flatten());
        result_page("step-result", parts).into_any_element()
    }

    /// The files of the step, and only the last correction if the step ran more than once.
    fn code(&self, step: &WorkStep, cx: &mut Context<Self>) -> AnyElement {
        let Some(code) = &self.code else {
            return result_none("no-result", "This step changed no file.", cx).into_any_element();
        };
        let changes = code.changes.read(cx);
        let only = changes.is_from_a_point();
        let (files, ..) = changes.size();
        if changes.loaded && files == 0 && !only {
            let pull = self.shown(cx).and_then(|work| {
                let opened = work.steps.iter().rev().filter_map(WorkStep::shown).flat_map(|result| &result.pulls);
                opened.into_iter().find_map(|pull| cx.replica().pulls.get(pull))
            });
            return match pull {
                Some(pull) => {
                    let open = Target::Pull { pull: pull.id.clone(), path: None, line: None };
                    let open = Button::new("open-change", "Show the change").on_click(go::go(open));
                    Empty::new(Icon::Pull, format!("The change is in PR #{}", pull.number), pull.title.clone())
                        .child(open)
                        .into_any_element()
                }
                None => result_none("no-result", "This step changed no file.", cx).into_any_element(),
            };
        }
        let point = self.correction(step, cx).map(|point| (step.key.clone(), point));
        let text = match (only, step.started_at) {
            (true, Some(at)) => format!("Only the correction of {}", words::time(at, cx.zone())),
            _ => "The whole change".into(),
        };
        let turn = point.map(|point| {
            let (name, from) =
                if only { ("Show the whole change", None) } else { ("Show only the correction", Some(point)) };
            let show = cx.listener(move |this, _: &ClickEvent, _, cx| this.show_from(from.clone(), cx));
            Button::new("change-part", name).quiet().on_click(show).into_any_element()
        });
        let (at, count) = code.diff.read(cx).place();
        let diff = code.diff.clone();
        let files = (count > 1).then(|| {
            Pager::new("change-file", "file", at, count)
                .on_step(move |back, _, cx| diff.update(cx, |diff, cx| diff.step(back, cx)))
                .into_any_element()
        });
        let part = turn.map(|turn| result_bar(text, [turn], cx).into_any_element());
        let bar = code.diff.update(cx, |diff, cx| diff.bar(None, files, cx));
        let diff = AnyView::from(code.diff.clone()).cached(StyleRefinement::default().size_full());
        work_column(part.into_iter().chain(bar), diff).into_any_element()
    }

    fn pulls(&self, result: &StepResult, cx: &mut Context<Self>) -> AnyElement {
        let known: Vec<Pull> = result.pulls.iter().filter_map(|pull| cx.replica().pulls.get(pull).cloned()).collect();
        if known.is_empty() {
            let reason = result.problems.first().map(|problem| problem.title.clone());
            let text = reason.unwrap_or_else(|| "The PR comes here when it is open.".into());
            return result_none("no-result", text, cx).into_any_element();
        }
        let parts: Vec<_> = known.iter().flat_map(|pull| self.pull_parts(pull, cx)).collect();
        result_page("step-result", parts).into_any_element()
    }

    fn pull_parts(&self, pull: &Pull, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let id = |name: &str| SharedString::from(format!("{name}-{}", pull.id));
        let mut parts = vec![
            pull_place(pull, cx),
            result_title(pull.title.clone(), None, cx).mt(px(2.)).mb(px(11.)).into_any_element(),
        ];
        let facts = facts(pull, cx).into_iter();
        parts.extend(facts.map(|(glyph, hue, text)| result_fact(glyph, hue, text, cx).into_any_element()));
        let body = pull.body.trim();
        if !body.is_empty() {
            let body = markdown_soft(id("pull-body"), body.to_string(), cx);
            parts.push(result_text(body).pt(px(11.)).pb(px(0.)).into_any_element());
        }
        let ask = pull.is_open().then(|| self.ask_button(pull, cx));
        let open = Button::new(id("open"), "Open in Reviews").on_click(go::go(Target::Review(pull.id.clone())));
        let url = pull.url.clone();
        let forge = Button::new(id("forge"), "View on Gitea").quiet().on_click(move |_, _, cx| cx.open_url(&url));
        let buttons = ask.into_iter().chain([open.into_any_element(), forge.into_any_element()]);
        parts.push(button_line(buttons).mt(px(16.)).into_any_element());
        parts
    }

    /// The colleagues who can read it, in a menu.
    fn ask_button(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let id = pull.id.clone();
        let is_open = self.readers.is(&id);
        let toggle = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.readers.toggle(id.clone(), window, cx);
            cx.notify();
        });
        let button = Button::new(SharedString::from(format!("ask-review-{}", pull.id)), "Ask a review");
        let button = button.selected(is_open).on_click(toggle);
        let this = cx.weak_entity();
        let menu = is_open.then(|| {
            let pull = pull.clone();
            let ask = {
                let (this, pull) = (this.clone(), pull.id.clone());
                move |login: String| -> pull::Press {
                    let (this, pull) = (this.clone(), pull.clone());
                    Box::new(move |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            this.readers.close(window, cx);
                            cx.command(Command::AskReviewer { pull: pull.clone(), login: login.clone() });
                            go::tell(format!("{} gets the request in Gitea", act::name(&login)), None, window, cx);
                            cx.notify();
                        });
                    })
                }
            };
            let menu = pull::reader_menu(&pull, self.readers.focus(), ask, cx);
            floating(Place::Below, menu, move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.readers.close(window, cx);
                    cx.notify();
                });
            })
        });
        with_menu(button, menu).into_any_element()
    }

    fn tests(&self, step: &WorkStep, result: &StepResult, cx: &mut Context<Self>) -> AnyElement {
        let mut parts = Vec::new();
        // The runs give the time.
        if result.runs.is_empty() || !result.text.is_empty() {
            parts.push(result_note(written(step, result, cx), cx).into_any_element());
        }
        if !result.text.is_empty() {
            parts.push(text("result-text", &result.text, cx));
        }
        if !result.runs.is_empty() {
            let command = (!result.command.is_empty()).then(|| code_word(result.command.clone()));
            let label = result_label("Runs", command, cx);
            parts.push(label.when(parts.is_empty(), |el| el.mt(px(0.))).into_any_element());
            let last = result.runs.len() - 1;
            let runs = result.runs.iter().enumerate();
            parts.extend(runs.map(|(at, run)| test_run(at, last, run, &result.tests, cx)));
        }
        let proofs: Vec<_> = result.tests.iter().filter(|test| !test.proves.is_empty()).collect();
        if !proofs.is_empty() {
            parts.push(result_label("For each criterion", None, cx).into_any_element());
        }
        for (index, test) in proofs.into_iter().enumerate() {
            let line = ResultLine::new(("proof", index), mark(test.passes, cx), test.proves.clone()).tight();
            parts.push(line.child(result_note(test.name.clone(), cx)).into_any_element());
        }
        if !result.tests.is_empty() {
            let file = self.test_file(step, cx).map(|file| {
                let open = OpenPath { path: file.into(), line: None };
                Button::new("open-tests", "Open the file")
                    .quiet()
                    .on_click(move |_, window, cx| window.dispatch_action(Box::new(open.clone()), cx))
                    .into_any_element()
            });
            let count = words::count(result.tests.len(), "test");
            parts.push(result_label(count, file, cx).into_any_element());
        }
        for (index, test) in result.tests.iter().enumerate() {
            let line = ResultLine::new(("test", index), mark(test.passes, cx), test.name.clone()).tight();
            parts.push(line.when(!test.detail.is_empty(), |line| line.end(test.detail.clone())).into_any_element());
        }
        result_page("step-result", parts).into_any_element()
    }

    /// The file that the turns of the step changed. With several, the first one that has a test in its name.
    fn test_file(&self, step: &WorkStep, cx: &App) -> Option<String> {
        let open = cx.replica().open.get(&self.id)?;
        let turns = open.turns.values().filter(|turn| step.turns.contains(&turn.id));
        let files: Vec<&String> = turns.flat_map(|turn| &turn.changed).map(|file| &file.path).collect();
        let is_test = |file: &&&String| words::file_name(file).to_lowercase().contains("test");
        files.iter().find(is_test).or_else(|| files.first()).map(|file| (*file).clone())
    }

    /// Shows what changed in this step since these files, or the whole change.
    fn show_from(&mut self, from: Option<(String, CheckpointId)>, cx: &mut Context<Self>) {
        if let Some(code) = &self.code {
            let point = from.as_ref().map(|(_, point)| point.clone());
            code.changes.update(cx, |changes, cx| changes.set_from(point, cx));
        }
        self.corrected = from;
    }

    /// A correction is of one run of one step. Another step or another run shows the whole change.
    pub(super) fn leave_correction(&mut self, cx: &mut Context<Self>) {
        let Some((key, point)) = &self.corrected else { return };
        let Some(step) = self.at(cx).filter(|step| step.model.gives == Gives::Code) else { return };
        if step.key != *key || self.correction(step, cx).as_ref() != Some(point) {
            self.show_from(None, cx);
        }
    }

    /// The state of the files before the last run of a step that ran more than once.
    fn correction(&self, step: &WorkStep, cx: &App) -> Option<CheckpointId> {
        let open = cx.replica().open.get(self.thread.read(cx).id())?;
        let started = step.started_at.filter(|_| step.runs > 1)?;
        let mut turns = open.turns.values().filter(|turn| step.turns.contains(&turn.id) && turn.started_at >= started);
        turns.next()?.checkpoint.clone()
    }
}

/// `Planner wrote it at 15:32`
fn written(step: &WorkStep, result: &StepResult, cx: &App) -> String {
    format!("{} wrote it at {}", crew::name_of(&step.model.profile, cx), words::time(result.at, cx.zone()))
}

fn text(id: &'static str, text: &str, cx: &App) -> AnyElement {
    result_text(markdown(id, text.to_string(), cx)).into_any_element()
}

fn mark(good: bool, cx: &App) -> AnyElement {
    let c = cx.colors();
    let (glyph, hue) = if good { (Icon::Check, c.added) } else { (Icon::Close, c.removed) };
    icon(glyph).size(px(size::ICON)).text_color(hue).into_any_element()
}

fn page(step: &WorkStep, result: &StepResult, cx: &App) -> AnyElement {
    if result.text.is_empty() {
        let text = format!("{} This step gives no page. Its messages are at the left.", result.summary);
        return result_none("no-result", text.trim().to_string(), cx).into_any_element();
    }
    let note = result_note(written(step, result, cx), cx).into_any_element();
    result_page("step-result", [note, text("result-text", &result.text, cx)]).into_any_element()
}

/// One run of the tests. The runs that Claude did not name are those of the end of the step.
fn test_run(at: usize, last: usize, run: &TestRun, tests: &[StepTest], cx: &App) -> AnyElement {
    let name = match (run.name.is_empty(), at) {
        (false, _) => run.name.clone(),
        (true, 0) => "First version".into(),
        (true, _) if at == last => "Corrected version".into(),
        (true, _) => format!("Version {}", at + 1),
    };
    let is_empty = run.passed + run.failed == 0;
    let said = match (run.passed, run.failed) {
        (0, 0) => "No tests ran".into(),
        (passed, 0) => format!("{passed} pass"),
        (0, failed) => format!("{failed} fail"),
        (passed, failed) => format!("{passed} pass, {failed} fail"),
    };
    let time = run.at.map(|at| words::time(at, cx.zone())).unwrap_or_default();
    let since = run.at.map(|at| cx.now().0 - at.0);
    let fresh = at == last && since.is_some_and(|since| (0..FRESH).contains(&since));
    let squares = TestFacts { passed: run.results(if at == last { tests } else { &[] }).into(), fresh };
    let quiet = || icon(Icon::Clock).size(px(size::ICON)).text_color(cx.colors().text_faint).into_any_element();
    let mark = if is_empty { quiet() } else { mark(run.failed == 0, cx) };
    run_tests(("test-run", at), mark, time, name, said, squares, cx)
}

fn problems(step: &WorkStep, result: &StepResult, cx: &App) -> AnyElement {
    let c = cx.colors();
    let by = format!("{} read the change without the conversation.", crew::name_of(&step.model.profile, cx));
    let mut parts = vec![result_note(by, cx).into_any_element()];
    if !result.text.is_empty() {
        parts.push(text("result-text", &result.text, cx));
    }
    if result.problems.is_empty() {
        parts.push(result_text("Nothing to correct.").into_any_element());
    }
    for (index, problem) in result.problems.iter().enumerate() {
        let mark = match (problem.fixed, problem.blocks) {
            (true, _) => mark(true, cx),
            (false, true) => icon(Icon::Warning).size(px(size::ICON)).text_color(c.removed).into_any_element(),
            (false, false) => icon(Icon::Warning).size(px(size::ICON)).text_color(c.text_faint).into_any_element(),
        };
        let state = match (problem.fixed, problem.blocks) {
            (true, _) => "Corrected",
            (false, true) => "Blocks the merge",
            (false, false) => "To read",
        };
        let line = ResultLine::new(("problem", index), mark, problem.title.clone()).end(state);
        let text = |text: &str| markdown_soft(("problem-text", index), text.to_string(), cx);
        let line = line.children((!problem.text.is_empty()).then(|| text(&problem.text)));
        let line = match place(&problem.place) {
            Some(open) => line
                .child(file_place(problem.place.clone(), cx))
                .on_click(move |_, window, cx| window.dispatch_action(Box::new(open.clone()), cx)),
            None => line,
        };
        parts.push(line.into_any_element());
    }
    result_page("step-result", parts).into_any_element()
}

/// `src/order.ts:42`
fn place(place: &str) -> Option<OpenPath> {
    let (path, line) = match place.rsplit_once(':') {
        Some((path, line)) => (path, line.parse().ok()),
        None => (place, None),
    };
    (!path.trim().is_empty()).then(|| OpenPath { path: path.trim().to_string().into(), line })
}

/// Keeps the names of the branches in the font of the code.
fn pull_place(pull: &Pull, cx: &App) -> AnyElement {
    let branch = |name: &str| code_word(name.to_string());
    let words = [
        result_note(format!("PR #{},", pull.number), cx).into_any_element(),
        branch(&pull.head.branch),
        result_note("into", cx).into_any_element(),
        branch(&pull.base.branch),
    ];
    result_words(words, cx).into_any_element()
}

/// What a pull request needs before its merge, one fact for each line.
fn facts(pull: &Pull, cx: &App) -> Vec<(Icon, Hsla, String)> {
    let c = cx.colors();
    let base = &pull.base.branch;
    match pull.state {
        PullState::Merged => {
            let at = pull.closed_at.map(|at| format!(" at {}", words::time(at, cx.zone()))).unwrap_or_default();
            return vec![(Icon::Merge, c.hues.violet, format!("Merged into {base}{at}"))];
        }
        PullState::Closed => return vec![(Icon::Close, c.text_soft, "Closed without a merge".into())],
        PullState::Open => {}
    }
    let state = pull.checks.as_ref().and_then(|checks: &Checks| checks.state);
    let checks = match state {
        Some(CheckState::Failure) => Some((Icon::Close, c.removed, "A check failed".to_string())),
        Some(CheckState::Pending) => Some((Icon::Clock, c.text_faint, "The checks run".to_string())),
        Some(_) => Some((Icon::Check, c.added, "The checks pass".to_string())),
        None => None,
    };
    let conflict = match pull.conflict {
        true => (Icon::Warning, c.removed, format!("Conflict with {base}")),
        false => (Icon::Check, c.added, format!("No conflict with {base}")),
    };
    let (sign, said) = readers(pull);
    let hue = match sign {
        Icon::Check => c.added,
        Icon::Close => c.removed,
        _ => c.text_faint,
    };
    checks.into_iter().chain([conflict, (sign, hue, said)]).collect()
}

/// What the colleagues said. A review of an older commit does not count, as in `pull::stand`.
fn readers(pull: &Pull) -> (Icon, String) {
    let who = |state| {
        let people = pull.reviewers.iter().filter(move |one| one.state == state && !one.old);
        people.map(|one| words::sentence(&one.login)).collect::<Vec<_>>()
    };
    let (changes, approved, asked) =
        (who(ReviewerState::ChangesRequested), who(ReviewerState::Approved), who(ReviewerState::Asked));
    match (changes.len(), approved.is_empty(), asked.len()) {
        (1, ..) => (Icon::Close, format!("{} asks for changes", words::and(changes))),
        (2.., ..) => (Icon::Close, format!("{} ask for changes", words::and(changes))),
        (0, false, _) => (Icon::Check, format!("{} approved it", words::and(approved))),
        (0, true, 0) => (Icon::People, "No colleague reads it".into()),
        (0, true, 1) => (Icon::Clock, format!("{} has not read it yet", words::and(asked))),
        (0, true, _) => (Icon::Clock, format!("{} have not read it yet", words::and(asked))),
    }
}

#[cfg(test)]
mod checks {
    use super::*;
    use protocol::{Reviewer, fixtures};

    #[test]
    fn the_colleague_who_asks_for_changes_comes_first() {
        let one = |login: &str, state, old| Reviewer { login: login.into(), state, at: None, old };
        let said = |reviewers| readers(&Pull { reviewers, ..fixtures::pull("p") }).1;
        let approved = |old| one("wren", ReviewerState::Approved, old);
        assert_eq!(said(vec![approved(false)]), "Wren approved it");
        assert_eq!(said(vec![approved(true)]), "No colleague reads it", "the approval is of an older commit");
        let changes = one("heron", ReviewerState::ChangesRequested, false);
        assert_eq!(said(vec![approved(false), changes]), "Heron asks for changes");
        assert_eq!(said(vec![one("heron", ReviewerState::Asked, false)]), "Heron has not read it yet");
    }

    #[test]
    fn a_place_opens_its_file_at_its_line() {
        let open = place("src/order.ts:42").unwrap();
        assert_eq!((&*open.path, open.line), ("src/order.ts", Some(42)));
        assert_eq!(place("src/order.ts").map(|open| open.line), Some(None));
        assert_eq!(place(""), None);
    }
}
