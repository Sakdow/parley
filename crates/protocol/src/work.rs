//! The work of Claude on a ticket: an ordered list of steps, each one with its own result and its own part of the
//! conversation. One thread has all the turns of the work.

use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub id: WorkId,
    pub workspace: WorkspaceId,
    pub ticket: TicketId,
    /// The conversation of all the steps.
    pub thread: ThreadId,
    /// What the user told Claude before the start.
    #[serde(default)]
    pub note: String,
    pub steps: Vec<WorkStep>,
    /// No step starts until the user goes on. The step that runs goes to its end.
    #[serde(default)]
    pub paused: bool,
    /// What the user chose in the message box, for the steps that have no choice of their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<Effort>,
    /// What starts when the turn that the user stopped ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<StepStart>,
    pub started_at: Timestamp,
    /// All the steps ended, or the user ended the work.
    #[serde(default)]
    pub ended_at: Option<Timestamp>,
    /// The archive of the conversation ended the work. The work goes on when the conversation comes back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    /// What happened, from the oldest. The conversation has one line for each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<WorkEvent>,
}

/// One thing that happened in a work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkEvent {
    pub at: Timestamp,
    /// The key of the step.
    pub step: String,
    /// The turn that ended with it. `None` for what happened on the forge.
    #[serde(default)]
    pub turn: Option<TurnId>,
    /// How long the step ran before it.
    #[serde(default)]
    pub secs: u32,
    pub did: StepDid,
}

/// What a step gave, or what happened to its pull request. `back` says that the work went back to a step before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepDid {
    Planned {
        lines: u32,
    },
    /// `again` for a correction. The turns of the step have the files.
    Changed {
        again: bool,
    },
    Tested {
        passed: u32,
        failed: u32,
        back: bool,
    },
    /// `first` is the title of the first problem that is open.
    Found {
        open: u32,
        fixed: u32,
        first: String,
        back: bool,
    },
    Wrote,
    Chose {
        steps: u32,
    },
    Opened {
        pull: PullId,
    },
    /// The user asked a person to read the pull request.
    Asked {
        pull: PullId,
        login: String,
    },
    Merged {
        pull: PullId,
    },
}

/// A step that runs again, with the words of the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepStart {
    pub step: String,
    pub note: String,
}

/// A step of one work. It keeps a copy of its model, so a change in the settings never changes a work that started.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkStep {
    /// The id of the model, with a number when the work has the same step two times. It is alone in the work.
    pub key: String,
    pub model: StepModel,
    /// The key of the step that runs again if this one finds a problem.
    #[serde(default)]
    pub back: Option<String>,
    /// How many times it runs before it asks the user. 0 is `LOOPS`.
    #[serde(default)]
    pub max: u32,
    /// The agents that do it at the same time. 0 lets Claude choose.
    #[serde(default)]
    pub workers: u32,
    pub state: StepState,
    /// How many times it ran.
    #[serde(default)]
    pub runs: u32,
    /// What the user said for it before it started. Claude reads it when it starts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<StepNote>,
    /// The turns of its part of the conversation, from the first. A message of the user goes to the step that it is about.
    #[serde(default)]
    pub turns: Vec<TurnId>,
    #[serde(default)]
    pub result: Option<StepResult>,
    /// The result of the run before, while the step runs again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<StepResult>,
    /// The key of the step whose problems this run corrects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_by: Option<String>,
    #[serde(default)]
    pub started_at: Option<Timestamp>,
    #[serde(default)]
    pub ended_at: Option<Timestamp>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    #[default]
    Waiting,
    Running,
    /// Its result is there and the work waits for the user before the next step.
    Asks,
    /// Claude stopped before the end of the step.
    Stopped,
    Done,
    /// A step before it ran again, so its result can be wrong. The result stays until the step runs again.
    Stale,
}

/// What Claude gives at the end of a step.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepResult {
    /// One line, for the lists.
    pub summary: String,
    /// The page of the step, in Markdown.
    pub text: String,
    pub problems: Vec<StepProblem>,
    pub tests: Vec<StepTest>,
    /// Each time that the tests ran, from the first. The runs of an earlier result stay.
    pub runs: Vec<TestRun>,
    /// The command that runs the tests.
    pub command: String,
    /// What must be true at the end, when the ticket does not say it.
    pub criteria: Vec<String>,
    /// What Claude writes for the pull requests, before they exist.
    pub drafts: Vec<PullText>,
    pub pulls: Vec<PullId>,
    pub at: Timestamp,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepProblem {
    pub title: String,
    pub text: String,
    /// `path:line`, or empty.
    pub place: String,
    /// The work cannot go on with it.
    pub blocks: bool,
    pub fixed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepTest {
    pub name: String,
    pub passes: bool,
    /// The point of the ticket that it proves.
    pub proves: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TestRun {
    /// Such as « Before the change ». Empty for a run at the end of the step.
    pub name: String,
    pub passed: u32,
    pub failed: u32,
    pub at: Option<Timestamp>,
}

impl TestRun {
    /// The tests that a page can draw.
    const MOST: u32 = 10_000;

    /// One value for each test, true if it passed. `tests` are the ones that the step names. They give the order when
    /// they are the tests of this run.
    pub fn results(&self, tests: &[StepTest]) -> Vec<bool> {
        let passed = tests.iter().filter(|test| test.passes).count();
        if (passed, tests.len() - passed) == (self.passed as usize, self.failed as usize) {
            return tests.iter().map(|test| test.passes).collect();
        }
        let many = |count: u32, passes| std::iter::repeat_n(passes, count.min(Self::MOST) as usize);
        many(self.passed, true).chain(many(self.failed, false)).collect()
    }
}

/// The words of one pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PullText {
    /// The name of the repository. Empty when the work has only one.
    pub repo: String,
    pub title: String,
    pub body: String,
    pub commit: String,
}

/// The work of a ticket that starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkStart {
    pub id: WorkId,
    pub ticket: TicketId,
    pub workspace: WorkspaceId,
    pub repos: Vec<RepoId>,
    pub note: String,
    pub steps: Vec<PlannedStep>,
}

/// A step that the user puts in a work, before it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStep {
    pub model: StepModel,
    /// The id of the model of a step before this one.
    pub back: Option<String>,
    #[serde(default)]
    pub max: u32,
    #[serde(default)]
    pub workers: u32,
    /// What the user said for it before it started.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<StepNote>,
}

/// A message of the user about a step that did not start.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepNote {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
}

/// The runs of a step that finds a problem, before it asks the user.
pub const LOOPS: u32 = 3;

/// The numbered list of a plan, and the text around it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub before: String,
    pub lines: Vec<PlanLine>,
    pub after: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanLine {
    pub text: String,
    /// The files that it changes, as Claude names them.
    pub files: Vec<String>,
}

impl Plan {
    /// `None` for a text without a numbered list.
    pub fn read(text: &str) -> Option<Self> {
        let mut plan = Self::default();
        let mut is_after = false;
        for line in text.lines() {
            match (numbered(line), plan.lines.last_mut()) {
                (Some(text), _) if !is_after => plan.lines.push(PlanLine { text: text.into(), files: Vec::new() }),
                (_, None) => push_line(&mut plan.before, line),
                (_, Some(last)) if !is_after && (line.trim().is_empty() || line.starts_with([' ', '\t'])) => {
                    match files_of(line) {
                        Some(files) => last.files.extend(files),
                        None => push_line(&mut last.text, line.trim()),
                    }
                }
                _ => {
                    is_after = true;
                    push_line(&mut plan.after, line);
                }
            }
        }
        for text in plan.lines.iter_mut().map(|line| &mut line.text).chain([&mut plan.before, &mut plan.after]) {
            *text = text.trim().to_string();
        }
        (!plan.lines.is_empty()).then_some(plan)
    }
}

fn push_line(text: &mut String, line: &str) {
    text.push('\n');
    text.push_str(line);
}

/// The text of `2. Write the test`.
fn numbered(line: &str) -> Option<&str> {
    [". ", ") "].into_iter().find_map(|sign| {
        let (number, text) = line.split_once(sign)?;
        (!number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.trim())
    })
}

/// A line that has only names between backticks.
fn files_of(line: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = line.split('`').collect();
    let is_empty = |part: &&str| part.chars().all(|c| c.is_whitespace() || matches!(c, ',' | '-' | '*'));
    let has_only_names = parts.len() > 2 && parts.len() % 2 == 1 && parts.iter().step_by(2).all(is_empty);
    has_only_names.then(|| parts.iter().skip(1).step_by(2).map(|name| name.trim().to_string()).collect())
}

impl StepResult {
    /// The work cannot go on alone: a problem blocks it, or a test fails.
    pub fn is_wrong(&self) -> bool {
        self.problems.iter().any(|problem| problem.blocks && !problem.fixed)
            || self.tests.iter().any(|test| !test.passes)
    }
}

impl StepDid {
    /// What the result of a step says. A step that only talks gives nothing.
    pub fn of(step: &WorkStep, back: bool) -> Vec<Self> {
        let Some(result) = &step.result else { return Vec::new() };
        let count = |found: usize| u32::try_from(found).unwrap_or(u32::MAX);
        vec![match step.model.gives {
            Gives::Plan => Self::Planned { lines: Plan::read(&result.text).map_or(0, |plan| count(plan.lines.len())) },
            Gives::Code => Self::Changed { again: step.runs > 1 },
            Gives::Tests => {
                let passed = result.tests.iter().filter(|test| test.passes).count();
                Self::Tested { passed: count(passed), failed: count(result.tests.len() - passed), back }
            }
            Gives::Problems => {
                let mut open = result.problems.iter().filter(|problem| !problem.fixed);
                let first = open.next().map(|problem| problem.title.clone());
                let left = first.iter().count() + open.count();
                let fixed = count(result.problems.len() - left);
                Self::Found { open: count(left), fixed, first: first.unwrap_or_default(), back }
            }
            Gives::Pulls => return result.pulls.iter().map(|pull| Self::Opened { pull: pull.clone() }).collect(),
            Gives::Page => Self::Wrote,
            Gives::Steps => Self::Chose { steps: 0 },
            Gives::Nothing => return Vec::new(),
        }]
    }
}

impl WorkStep {
    /// What the page of the step shows.
    pub fn shown(&self) -> Option<&StepResult> {
        self.result.as_ref().or(self.before.as_ref())
    }

    /// The words of Claude wait for the pull requests to open.
    pub fn leaves(&self) -> bool {
        self.result.as_ref().is_some_and(|result| !result.drafts.is_empty())
    }

    pub fn runs_at_most(&self) -> u32 {
        if self.max == 0 { LOOPS } else { self.max }
    }
}

impl Work {
    /// The steps that did not start, ready to change. The id of the step to run again takes the place of its key.
    pub fn planned(&self) -> Vec<PlannedStep> {
        let id_of = |key: &String| self.step(key).map(|step| step.model.id.clone());
        let waiting = self.steps.iter().filter(|step| step.state == StepState::Waiting);
        let planned = waiting.map(|step| PlannedStep {
            model: step.model.clone(),
            back: step.back.as_ref().and_then(id_of),
            max: step.max,
            workers: step.workers,
            notes: step.notes.clone(),
        });
        planned.collect()
    }

    pub fn step(&self, key: &str) -> Option<&WorkStep> {
        self.steps.iter().find(|step| step.key == key)
    }

    /// The step where the work is: the one that runs or waits for the user, else the first that has to run.
    pub fn now(&self) -> Option<&WorkStep> {
        let is_at = |step: &&WorkStep| matches!(step.state, StepState::Running | StepState::Asks | StepState::Stopped);
        let to_run = |step: &&WorkStep| matches!(step.state, StepState::Waiting | StepState::Stale);
        self.steps.iter().find(is_at).or_else(|| self.steps.iter().find(to_run))
    }

    pub fn running(&self) -> Option<&WorkStep> {
        self.steps.iter().find(|step| step.state == StepState::Running)
    }

    /// The step where a message of the user goes when it names none.
    pub fn at(&self) -> Option<&WorkStep> {
        let is_at = |step: &&WorkStep| matches!(step.state, StepState::Running | StepState::Asks | StepState::Stopped);
        self.steps.iter().find(is_at).or_else(|| self.steps.iter().rfind(|step| step.runs > 0))
    }

    pub fn is_done(&self) -> bool {
        self.ended_at.is_some()
    }

    /// The results after this step stay, and can be wrong.
    pub fn make_stale_after(&mut self, key: &str) {
        for step in self.steps.iter_mut().skip_while(|step| step.key != key).skip(1) {
            if step.state != StepState::Waiting {
                step.state = StepState::Stale;
            }
            step.sent_by = None;
        }
    }

    /// The work once this step starts again, before the engine says so.
    pub fn redone(&self, key: &str) -> Self {
        let mut work = Self { paused: false, ended_at: None, ..self.clone() };
        work.make_stale_after(key);
        if let Some(step) = work.steps.iter_mut().find(|step| step.key == key) {
            step.state = StepState::Running;
            step.before = step.result.take().or(step.before.take());
            step.ended_at = None;
        }
        work
    }

    /// The pull request of the work comes from one of its next steps.
    pub fn opens_pull_later(&self) -> bool {
        !self.is_done() && self.steps.iter().any(|step| step.model.gives == Gives::Pulls && step.runs == 0)
    }

    /// The user ended the work before its last step.
    pub fn is_left(&self) -> bool {
        self.is_done() && self.steps.iter().any(|step| step.state != StepState::Done)
    }

    /// The turns of the step that ended with this event: those after its event before.
    pub fn turns_of_event(&self, at: usize) -> &[TurnId] {
        let turns = self.log.get(at).and_then(|event| {
            let step = self.step(&event.step)?;
            let place = |turn: &TurnId| step.turns.iter().position(|known| known == turn);
            let end = place(event.turn.as_ref()?)? + 1;
            let mut before = self.log[..at].iter().rev().filter(|one| one.step == event.step);
            let start = before.find_map(|one| place(one.turn.as_ref()?)).map_or(0, |at| at + 1);
            step.turns.get(start..end)
        });
        turns.unwrap_or_default()
    }

    /// The pull requests of the work, one for each repository that it changed. `thread` is its conversation.
    pub fn pulls<'a>(&'a self, thread: &'a Thread) -> impl Iterator<Item = &'a PullId> {
        let made = self.steps.iter().filter_map(WorkStep::shown).flat_map(|result| &result.pulls);
        made.chain(thread.delivered.as_ref().filter(|sent| self.step_with_pull(sent).is_none()))
    }

    /// The step that opened the pull request.
    pub fn step_with_pull(&self, pull: &PullId) -> Option<&WorkStep> {
        self.steps.iter().find(|step| step.shown().is_some_and(|result| result.pulls.contains(pull)))
    }

    /// The step whose part of the conversation has the turn.
    pub fn step_of(&self, turn: &TurnId) -> Option<&WorkStep> {
        self.steps.iter().find(|step| step.turns.contains(turn))
    }
}

impl CrewSettings {
    /// The steps of a list, ready for a work. A step that the settings lost stays out.
    pub fn planned(&self, list: &StepList) -> Vec<PlannedStep> {
        let planned = |listed: &ListedStep| {
            let own = listed.own.as_deref().cloned();
            let model = StepModel { stop: listed.stop, ..own.or_else(|| self.step(&listed.step))? };
            Some(PlannedStep {
                model,
                back: listed.back.clone(),
                max: listed.max,
                workers: listed.workers,
                notes: Vec::new(),
            })
        };
        list.steps.iter().filter_map(planned).collect()
    }

    /// The steps as a list keeps them. A step without a change follows its model, so a later change of the model shows
    /// in the list.
    pub fn listed(&self, steps: &[PlannedStep]) -> Vec<ListedStep> {
        let listed = |step: &PlannedStep| {
            let known = self.step(&step.model.id).map(|known| StepModel { stop: step.model.stop, ..known });
            ListedStep {
                step: step.model.id.clone(),
                stop: step.model.stop,
                back: step.back.clone(),
                max: step.max,
                workers: step.workers,
                own: (known.as_ref() != Some(&step.model)).then(|| Box::new(step.model.clone())),
            }
        };
        steps.iter().map(listed).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{thread, ticket, work, work_step};

    #[test]
    fn a_run_has_one_result_for_each_test() {
        let test = |passes| StepTest { passes, ..StepTest::default() };
        let run = |passed, failed| TestRun { passed, failed, ..TestRun::default() };
        let named = [test(true), test(false), test(true)];
        assert_eq!(run(2, 1).results(&named), [true, false, true], "the order of the step");
        assert_eq!(run(3, 1).results(&named), [true, true, true, false], "an older run has only its counts");
        assert_eq!(run(0, 0).results(&[]), [false; 0]);
        assert_eq!(run(u32::MAX, 0).results(&[]).len(), TestRun::MOST as usize);
    }

    #[test]
    fn an_event_has_the_turns_since_the_one_before_it() {
        let turns = ["one", "ask", "two"].map(TurnId::from);
        let code = WorkStep { turns: turns.to_vec(), ..work_step("code", StepState::Done) };
        let event = |turn: &str, again| WorkEvent {
            at: Timestamp(0),
            step: "code".into(),
            turn: Some(turn.into()),
            secs: 0,
            did: StepDid::Changed { again },
        };
        let log = vec![event("one", false), event("two", true), event("gone", true)];
        let work = Work { steps: vec![code], log, ..work("w", &thread("a"), &ticket("t")) };
        assert_eq!(work.turns_of_event(0), &turns[..1]);
        assert_eq!(work.turns_of_event(1), &turns[1..]);
        assert!(work.turns_of_event(2).is_empty() && work.turns_of_event(9).is_empty());
    }

    #[test]
    fn a_step_that_starts_again_keeps_its_result_and_doubts_the_ones_after_it() {
        let done = |key: &str| WorkStep {
            result: Some(StepResult { summary: key.into(), ..StepResult::default() }),
            ended_at: Some(Timestamp(3)),
            ..work_step(key, StepState::Done)
        };
        let steps = vec![done("plan"), done("code"), done("tests"), work_step("pull", StepState::Waiting)];
        let work = Work { steps, ended_at: Some(Timestamp(4)), ..work("w", &thread("a"), &ticket("t")) };
        let again = work.redone("code");
        let states: Vec<StepState> = again.steps.iter().map(|step| step.state).collect();
        assert_eq!(states, [StepState::Done, StepState::Running, StepState::Stale, StepState::Waiting]);
        assert!(!again.is_done());
        assert_eq!(again.steps[1].result, None);
        assert_eq!(again.steps[1].shown(), work.steps[1].result.as_ref(), "the page keeps the version before");
        assert_eq!(again.now(), Some(&again.steps[1]));
    }

    #[test]
    fn a_work_opens_its_pull_request_later_until_the_step_runs() {
        let mut pulls = work_step("pull", StepState::Waiting);
        (pulls.model.gives, pulls.runs) = (Gives::Pulls, 0);
        let mut work = Work { steps: vec![pulls], ..work("w", &thread("a"), &ticket("t")) };
        assert!(work.opens_pull_later());
        work.steps[0].runs = 1;
        assert!(!work.opens_pull_later());
        (work.steps[0].runs, work.ended_at) = (0, Some(Timestamp(1)));
        assert!(!work.opens_pull_later(), "the user ended the work");
    }

    #[test]
    fn a_result_says_what_the_step_did() {
        let of = |gives, result| {
            let model = StepModel { gives, ..StepModel::default() };
            StepDid::of(&WorkStep { model, result: Some(result), ..work_step("s", StepState::Done) }, true)
        };
        let problem = |title: &str, fixed| StepProblem { title: title.into(), fixed, ..StepProblem::default() };
        let problems = vec![problem("Done", true), problem("Two paths", false), problem("A name", false)];
        assert_eq!(
            of(Gives::Problems, StepResult { problems, ..StepResult::default() }),
            [StepDid::Found { open: 2, fixed: 1, first: "Two paths".into(), back: true }]
        );
        let tests = vec![StepTest { passes: true, ..StepTest::default() }, StepTest::default()];
        assert_eq!(
            of(Gives::Tests, StepResult { tests, ..StepResult::default() }),
            [StepDid::Tested { passed: 1, failed: 1, back: true }]
        );
        assert_eq!(
            of(Gives::Plan, StepResult { text: "1. One\n2. Two".into(), ..StepResult::default() }),
            [StepDid::Planned { lines: 2 }]
        );
        assert!(of(Gives::Nothing, StepResult::default()).is_empty());
    }

    #[test]
    fn a_line_with_the_other_sign_in_its_text_is_a_line_too() {
        let plan = Plan::read("1) Write the test. It fails first\n2) Correct it. Then clean").unwrap();
        let texts: Vec<&str> = plan.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, ["Write the test. It fails first", "Correct it. Then clean"]);
    }

    #[test]
    fn a_plan_gives_its_lines_with_their_files() {
        let text = "The hold counts each unit once.\n\n1. Count the units\n   `order.ts`, `hold.ts`\n2. Add the test\n   It fails first.\n\nThe price stays out.\n1. Not a step";
        let plan = Plan::read(text).unwrap();
        let line = |text: &str, files: &[&str]| PlanLine {
            text: text.into(),
            files: files.iter().map(ToString::to_string).collect(),
        };
        assert_eq!(plan.before, "The hold counts each unit once.");
        assert_eq!(
            plan.lines,
            [line("Count the units", &["order.ts", "hold.ts"]), line("Add the test\nIt fails first.", &[])]
        );
        assert_eq!(plan.after, "The price stays out.\n1. Not a step");
        assert_eq!(Plan::read("Only words."), None);
    }
}
