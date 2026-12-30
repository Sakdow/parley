//! Claude works on a ticket, step by step. The words of the false Claude for a step that runs come from here too.

use super::{
    DAY, HOUR, MINUTE, ago,
    threads::{Script, repo, thread},
};
use crate::Demo;
use core_logic::tools::FinishStep;
use protocol::*;

const TICKET: &str = "ticket_STORE-214";
const THREAD: &str = "th_work";
const PULL: &str = "pr_41";

const PLAN: &str = "\
The search keeps the best part of each page and drops the others. The answer must be the whole page, with its title.

1. Read all the parts of the pages that match, in their order
   `search/db.ts`
2. Build the page from its parts, without the lines that two parts share
   `search/page.ts`
3. Give the page to the bot in place of the part
   `search/operations.ts`

The limit of 20 parts stays. The longest guide has 14 parts.";

const CODE: &str = "The node reads the parts in one query, then builds the page. A short page does not change.";

const GUIDE: &str = "\
## Before you start

Open the test bot. It reads the copy of the guides, so nothing leaves.

## The checks

1. Ask for `refund policy`. The answer starts with the title of the page.
2. Scroll to its end. The last line is the address of the support team.
3. Ask for `opening hours`. This page has one part, so the answer looks like before.";

const PULL_TEXT: &str = "\
The search gives the whole page in place of its best part. A page of one part does not change.

## Tests

Run `npm test -- page`. The test of the longest guide needs the database.";

/// Where the work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Moment {
    /// The plan waits for the user.
    Plan,
    /// Claude reads the change. Three steps ended.
    Review,
    /// The pull request is open and waits for the user.
    Pull,
    Merged,
}

fn problem(title: &str, text: &str, place: &str, blocks: bool, fixed: bool) -> StepProblem {
    StepProblem { title: title.into(), text: text.into(), place: place.into(), blocks, fixed }
}

fn test(name: &str, proves: &str, detail: &str) -> StepTest {
    StepTest { name: name.into(), passes: true, proves: proves.into(), detail: detail.into() }
}

fn result(gives: Gives, summary: &str, at: i64) -> StepResult {
    let mut result = StepResult { summary: summary.into(), at: ago(at), ..StepResult::default() };
    match gives {
        Gives::Plan => result.text = PLAN.into(),
        Gives::Code => result.text = CODE.into(),
        Gives::Tests => {
            let run = |name: &str, passed, failed, before: i64| TestRun {
                name: name.into(),
                passed,
                failed,
                at: Some(ago(at + before)),
            };
            result.command = "npm test -- page".into();
            result.runs =
                vec![run("Before the change", 1, 3, 14 * MINUTE), run("", 3, 1, 6 * MINUTE), run("", 4, 0, 0)];
            result.tests = vec![
                test(
                    "A page of 4 parts comes whole, with its title",
                    "The whole page, with its title",
                    "npm test -- page",
                ),
                test("Two parts share 400 characters and the page has them once", "", "npm test -- page"),
                test(
                    "The longest guide comes in one query",
                    "The limit is still right for the guides",
                    "npm run test:db",
                ),
                test("A page of one part does not change", "", "npm test -- operations"),
            ];
        }
        Gives::Problems => {
            result.problems = vec![
                problem(
                    "The parts come in the order of the text",
                    "`part` is a text in the table, so part 10 comes before part 2. A page of more than 9 parts is mixed.",
                    "search/db.ts:121",
                    true,
                    true,
                ),
                problem(
                    "The header can stay in a page without a title",
                    "`withoutHeader` looks for a line that some old pages do not have. The page then starts with its address.",
                    "search/page.ts:5",
                    false,
                    false,
                ),
            ];
        }
        Gives::Pulls => result.pulls = vec![PULL.into()],
        _ => result.text = GUIDE.into(),
    }
    result
}

/// What the Reviewer found before the correction.
fn first_read() -> StepResult {
    let mut first = result(Gives::Problems, "1 problem to correct", 18 * MINUTE);
    first.problems.truncate(1);
    first.problems.iter_mut().for_each(|problem| problem.fixed = false);
    first
}

/// The words of the false Claude at the end of a step.
pub fn finished(step: &WorkStep) -> FinishStep {
    let summary = match step.model.gives {
        Gives::Plan => "The bot gets the whole page",
        Gives::Code => "3 files, one query more",
        Gives::Tests => "4 tests pass",
        Gives::Problems => "1 problem corrected, 1 to know",
        Gives::Pulls => "One pull request",
        _ => "Three checks by hand",
    };
    let given = result(step.model.gives, summary, 0);
    let words = PullText {
        repo: "nodes".into(),
        title: "fix(search): return the whole page".into(),
        body: "The node returns the whole page. It builds it from its parts.".into(),
        commit: "fix(search): return the whole page".into(),
    };
    FinishStep {
        step: step.key.clone(),
        summary: given.summary,
        text: given.text,
        problems: given.problems,
        tests: given.tests,
        criteria: Vec::new(),
        pulls: if step.model.gives == Gives::Pulls { vec![words] } else { Vec::new() },
        steps: Vec::new(),
        runs: Vec::new(),
        command: given.command,
    }
}

/// The steps of the first list, with the guide of the manual tests after the tests.
fn steps(settings: &CrewSettings) -> Vec<PlannedStep> {
    let mut steps = settings.planned(&settings.first_list());
    let guide = settings.step("qa-guide");
    let after = steps.iter().position(|step| step.model.gives == Gives::Tests).map_or(0, |at| at + 1);
    if let Some(model) = guide {
        steps.insert(after, PlannedStep { model, back: None, max: 0, workers: 0, notes: Vec::new() });
    }
    steps
}

/// The runs of the steps, in the order of their time. The tests and the Reviewer send the code back one time each.
fn runs(moment: Moment) -> Vec<&'static str> {
    let first = ["plan"];
    let read = ["code", "tests", "code again", "tests again", "qa-guide", "review"];
    let end: &[&str] = match moment {
        Moment::Plan => return first.into(),
        Moment::Review => &["review again"],
        Moment::Pull | Moment::Merged => &["review corrected", "pr"],
    };
    first.into_iter().chain(read).chain(end.iter().copied()).collect()
}

/// Writes the conversation of one run.
fn talk(script: &mut Script, run: &str) {
    match run {
        "plan" => script
            .ask(Origin::You, "Keep the short pages as they are.", 95 * MINUTE, Some(88 * MINUTE))
            .agent("call_planner", "Find where the parts go", "planner", "Find why the search returns one part.",
                Some("`operations.ts` keeps the best part of each page, line 133."))
            .by("call_planner", ToolVerb::Search, "bestPart", Some("4 matches"))
            .by("call_planner", ToolVerb::Read, "search/operations.ts", Some("212 lines"))
            .by("call_planner", ToolVerb::Read, "search/db.ts", Some("104 lines"))
            .says("call_planner", "The table has all the parts. The search drops them after the sort.")
            .say("The table already has all the parts of a page, so no new index is necessary. The plan has three steps."),
        "code" => script
            .ask(Origin::You, "", 80 * MINUTE, Some(52 * MINUTE))
            .agent("call_coder", "Write the plan", "writer", "Write the three steps of the plan.", Some("3 files changed."))
            .say("The Writer takes the three files. They depend on each other, so one agent is enough.")
            .by("call_coder", ToolVerb::Read, "search/db.ts", Some("104 lines"))
            .by("call_coder", ToolVerb::Edit, "search/db.ts", Some("+32 -0"))
            .by("call_coder", ToolVerb::Write, "search/page.ts", Some("+27 -0"))
            .by("call_coder", ToolVerb::Edit, "search/operations.ts", Some("+12 -6"))
            .says("call_coder", "The page is built outside the query, so a test can read it alone.")
            .tool("Bash", ToolVerb::Run, "npm test", "14 tests pass"),
        "code again" => script
            .ask(Origin::You, "", 41 * MINUTE, Some(37 * MINUTE))
            .report(&[("search/page.ts", 6, 2)], Vec::new())
            .say("Two parts share some lines, and the page had them two times. `rebuildPage` now drops the shared part."),
        "tests" => script
            .ask(Origin::You, "", 51 * MINUTE, Some(41 * MINUTE))
            .agent("call_prover", "Prove each point", "tester", "Prove each point of the ticket.", Some("3 of 4 tests pass."))
            .by("call_prover", ToolVerb::Write, "search/page.test.ts", Some("88 lines"))
            .by("call_prover", ToolVerb::Run, "npm test -- page", Some("1 test fails"))
            .say("Each point of the ticket has its test. The one of the shared lines fails."),
        "tests again" => script
            .ask(Origin::You, "", 36 * MINUTE, Some(33 * MINUTE))
            .tool("Bash", ToolVerb::Run, "npm test -- page", "4 tests pass")
            .say("The four tests pass. The one of the longest guide reads a real table."),
        "qa-guide" => script
            .ask(Origin::You, "", 32 * MINUTE, Some(27 * MINUTE))
            .agent("call_guide", "Write the checks", "qa-writer", "Write the checks that a person does.", Some("3 checks."))
            .by("call_guide", ToolVerb::Read, "docs/bot.md", Some("61 lines"))
            .say("Three checks, for a person who has the test bot."),
        "review" => script
            .ask(Origin::You, "", 26 * MINUTE, Some(18 * MINUTE))
            .agent("call_reader", "Read the change", "reviewer", "Read the change without the conversation.",
                Some("One problem blocks: the order of the parts."))
            .by("call_reader", ToolVerb::Read, "search/db.ts", Some("136 lines"))
            .say("The order of the parts is wrong after part 9, so Claude goes back to the code."),
        "review corrected" => script
            .ask(Origin::You, "", 18 * MINUTE, Some(17 * MINUTE))
            .say("The parts now come in the order of their number. Nothing else blocks."),
        "review again" => script
            .ask(Origin::You, "", 6 * MINUTE, None)
            .agent("call_reader_1", "Read the change", "reviewer", "Read the change without the conversation.", None)
            .by("call_reader_1", ToolVerb::Read, "search/db.ts", Some("136 lines"))
            .by("call_reader_1", ToolVerb::Read, "search/page.ts", Some("31 lines"))
            .says("call_reader_1", "The order of the parts comes from a text. I look at what the table has.")
            .by("call_reader_1", ToolVerb::Run, "npm run query -- parts", None)
            .say("The Reviewer reads the change. It does not see this conversation."),
        _ => script
            .ask(Origin::You, "", 17 * MINUTE, Some(16 * MINUTE))
            .say("The branch has the three files and their test. The description says what the bot reads now."),
    };
}

pub fn at_work(demo: &mut Demo, moment: Moment) {
    super::crew::own(demo);
    let (ran, last) = match moment {
        Moment::Plan => (1, StepState::Asks),
        Moment::Review => (5, StepState::Running),
        Moment::Pull => (6, StepState::Asks),
        Moment::Merged => (6, StepState::Done),
    };
    let Some(ticket) = demo.state.tickets.get(&TicketId::from(TICKET)).cloned() else { return };
    let planned = steps(&demo.state.settings.crew);
    let title = format!("{} {}", ticket.key, ticket.title);
    let work = WorkId::from("work_214");
    let is_running = last == StepState::Running;
    let owner = Thread {
        work: Some(work.clone()),
        status: if is_running { ThreadStatus::Working } else { ThreadStatus::Idle },
        activity: if is_running { Activity::Thinking } else { Activity::Quiet },
        ..thread(THREAD, &title, vec![repo("repo_nodes")], if is_running { 0 } else { 15 * MINUTE })
    };
    let mut script = Script::new(demo, owner);
    let written = runs(moment).into_iter().filter_map(|run| {
        talk(&mut script, run);
        script.of_step(run.split(' ').next()?)
    });
    let written: Vec<Turn> = written.collect();
    let mut steps: Vec<WorkStep> = Vec::new();
    for (index, PlannedStep { model, back, max, workers, notes }) in planned.into_iter().enumerate() {
        let key = model.id.clone();
        let state = match index + 1 {
            at if at < ran => StepState::Done,
            at if at == ran => last,
            _ => StepState::Waiting,
        };
        let has_run = state != StepState::Waiting;
        let own: Vec<&Turn> = written.iter().filter(|turn| turn.step.as_deref() == Some(&key)).collect();
        let given = has_run && state != StepState::Running;
        let (started_at, ended_at) = own.last().map(|turn| (Some(turn.started_at), turn.ended_at)).unwrap_or_default();
        let summary = match model.gives {
            Gives::Plan => "The bot gets the whole page",
            Gives::Code => "3 files",
            Gives::Tests => "4 tests pass",
            Gives::Problems => "1 problem corrected, 1 to know",
            Gives::Pulls => "One pull request",
            _ => "Three checks by hand",
        };
        let at = ended_at.map_or(0, |at| crate::NOW.0 - at.0);
        // The Reviewer reads the change again after its first problem.
        let again = is_running && state == StepState::Running;
        steps.push(WorkStep {
            result: given.then(|| result(model.gives, summary, at)),
            before: again.then(first_read),
            turns: own.iter().map(|turn| turn.id.clone()).collect(),
            runs: u32::try_from(own.len()).unwrap_or_default(),
            key,
            model,
            back,
            max,
            workers,
            state,
            notes,
            sent_by: None,
            started_at,
            ended_at,
        });
    }
    let log = log(&steps, &written, moment);
    demo.put(Change::Work(Box::new(Work {
        id: work,
        workspace: "ws_support".into(),
        ticket: ticket.id.clone(),
        thread: THREAD.into(),
        note: "Keep the short pages as they are.".into(),
        steps,
        log,
        archived: false,
        paused: false,
        model: None,
        effort: None,
        then: None,
        started_at: ago(95 * MINUTE),
        ended_at: (moment == Moment::Merged).then(|| ago(4 * MINUTE)),
    })));
    demo.put(Change::Decision(question()));
    if moment >= Moment::Pull {
        opened(demo, moment == Moment::Merged);
    }
}

/// What the steps did until now. The tests found a problem in the code one time.
fn log(steps: &[WorkStep], turns: &[Turn], moment: Moment) -> Vec<WorkEvent> {
    // The run of the step that ended the last at this time.
    let ran_until = |step: &WorkStep, at: Timestamp| {
        let mut own = turns.iter().filter(|turn| step.turns.contains(&turn.id));
        own.rfind(|turn| turn.ended_at.is_some_and(|end| end <= at)).map(|turn| turn.id.clone())
    };
    let of = |gives: Gives| steps.iter().find(|step| step.model.gives == gives);
    let event = |gives: Gives, at: i64, minutes: u32, did: StepDid| {
        let step = of(gives)?;
        Some(WorkEvent { at: ago(at), step: step.key.clone(), turn: ran_until(step, ago(at)), secs: minutes * 60, did })
    };
    let tested = |passed, failed| StepDid::Tested { passed, failed, back: failed > 0 };
    let found = |open, fixed, first: &str| StepDid::Found { open, fixed, first: first.into(), back: open > 0 };
    let pull = PullId::from(PULL);
    let mut log = vec![event(Gives::Plan, 88 * MINUTE, 7, StepDid::Planned { lines: 3 })];
    if moment > Moment::Plan {
        log.extend([
            event(Gives::Code, 52 * MINUTE, 28, StepDid::Changed { again: false }),
            event(Gives::Tests, 41 * MINUTE, 10, tested(3, 1)),
            event(Gives::Code, 37 * MINUTE, 4, StepDid::Changed { again: true }),
            event(Gives::Tests, 33 * MINUTE, 4, tested(4, 0)),
            event(Gives::Page, 27 * MINUTE, 5, StepDid::Wrote),
            event(Gives::Problems, 18 * MINUTE, 8, found(1, 0, "The parts come in the order of the text")),
        ]);
    }
    if moment > Moment::Review {
        log.push(event(Gives::Problems, 17 * MINUTE, 3, found(0, 1, "")));
        log.push(event(Gives::Pulls, 16 * MINUTE, 1, StepDid::Opened { pull: pull.clone() }));
    }
    if moment == Moment::Merged {
        log.push(event(Gives::Pulls, 15 * MINUTE, 0, StepDid::Asked { pull: pull.clone(), login: "robin".into() }));
        log.push(event(Gives::Pulls, 4 * MINUTE, 0, StepDid::Merged { pull }));
    }
    log.into_iter().flatten().collect()
}

/// Claude stopped in the middle of its plan for an answer.
pub fn held(demo: &mut Demo) {
    at_work(demo, Moment::Plan);
    let Some(mut work) = demo.state.works.values().find(|work| work.thread.as_str() == THREAD).cloned() else { return };
    if let Some(plan) = work.steps.first_mut() {
        (plan.state, plan.result, plan.ended_at) = (StepState::Running, None, None);
    }
    demo.put(Change::Work(Box::new(work)));
    if let Some(thread) = demo.state.threads.get(&ThreadId::from(THREAD)).cloned() {
        demo.put(Change::Thread(Thread { status: ThreadStatus::Working, activity: Activity::Quiet, ..thread }));
    }
    demo.put(Change::Decision(Decision { answer: None, answered_at: None, ..question() }));
}

/// The question of the plan, which the user answered.
fn question() -> Decision {
    let turn = TurnId::from(format!("{THREAD}_t0"));
    let choice = |label: &str, detail: &str| Choice { label: label.into(), detail: detail.into() };
    Decision {
        id: "ask_limit".into(),
        workspace: "ws_support".into(),
        thread: Some(THREAD.into()),
        turn: Some(turn),
        kind: DecisionKind::Question {
            text: "What does the bot get for a page of more than 20 parts?".into(),
            choices: vec![
                choice("The first 20 parts (Recommended)", "The answer stays under the limit of the model."),
                choice("All of it", "One guide has 31 parts in the archive. It costs 9,000 tokens."),
            ],
            many: false,
        },
        created_at: ago(92 * MINUTE),
        answer: Some(Answer::Choose { picked: vec![0], text: None }),
        answered_at: Some(ago(91 * MINUTE)),
        expired: false,
        before: Vec::new(),
        next: None,
    }
}

fn opened(demo: &mut Demo, merged: bool) {
    let Some(known) = demo.state.pulls.get(&PullId::from("pr_4")).cloned() else { return };
    demo.put(Change::Pull(Box::new(Pull {
        id: PULL.into(),
        number: 41,
        title: "fix(search): return the whole page".into(),
        url: "https://git.atelier.test/atelier/nodes/pulls/41".into(),
        head: PullRef { branch: "fix/whole-page".into(), sha: "c".repeat(40) },
        added: 75,
        removed: 6,
        files: 3,
        commits: 1,
        remarks: 0,
        created_at: ago(16 * MINUTE),
        updated_at: ago(16 * MINUTE),
        state: if merged { PullState::Merged } else { PullState::Open },
        closed_at: merged.then(|| ago(4 * MINUTE)),
        merged_by: merged.then(|| "you".into()),
        body: PULL_TEXT.into(),
        reviewers: Vec::new(),
        ..known
    })));
    super::change(demo, THREAD, |thread| thread.subjects.push(Subject::Pull { pull: PULL.into() }));
}

/// More tickets where Claude works, for the lists.
pub fn others(demo: &mut Demo) {
    for (key, ran, last, age) in [
        ("STORE-221", 1, StepState::Asks, HOUR),
        ("HELP-219", 3, StepState::Running, 40 * MINUTE),
        ("STORE-201", 5, StepState::Done, DAY),
    ] {
        let id = format!("ticket_{key}");
        let Some(ticket) = demo.state.tickets.get(&TicketId::from(id)).cloned() else { continue };
        let owner = thread(&format!("th_{key}"), &format!("{key} {}", ticket.title), vec![repo("repo_nodes")], age);
        let work = WorkId::from(format!("work_{key}"));
        let is_running = last == StepState::Running;
        let owner = Thread {
            work: Some(work.clone()),
            status: if is_running { ThreadStatus::Working } else { ThreadStatus::Idle },
            ..owner
        };
        let mut steps = Vec::new();
        let list = demo.state.settings.crew.first_list();
        for (index, planned) in demo.state.settings.crew.planned(&list).into_iter().enumerate() {
            let state = match index + 1 {
                at if at < ran => StepState::Done,
                at if at == ran => last,
                _ => StepState::Waiting,
            };
            let started = state != StepState::Waiting;
            let given =
                matches!(state, StepState::Done | StepState::Asks).then(|| result(planned.model.gives, "", age));
            let criteria = match planned.model.gives {
                Gives::Plan if key == "STORE-221" => {
                    ["A paid order has the button, and a cancelled one does not", "One click sends one receipt"]
                        .map(String::from)
                        .into()
                }
                _ => Vec::new(),
            };
            steps.push(WorkStep {
                key: planned.model.id.clone(),
                model: planned.model,
                back: planned.back,
                max: planned.max,
                workers: planned.workers,
                state,
                runs: u32::from(started),
                notes: Vec::new(),
                turns: Vec::new(),
                result: given.map(|result| StepResult { pulls: Vec::new(), criteria, ..result }),
                before: None,
                sent_by: None,
                started_at: started.then(|| ago(age)),
                ended_at: None,
            });
        }
        demo.put(Change::Work(Box::new(Work {
            id: work,
            workspace: "ws_support".into(),
            ticket: ticket.id,
            thread: owner.id.clone(),
            note: String::new(),
            steps,
            archived: false,
            log: Vec::new(),
            paused: false,
            model: None,
            effort: None,
            then: None,
            started_at: ago(age + HOUR),
            ended_at: (last == StepState::Done).then(|| ago(age)),
        })));
        demo.put(Change::Thread(owner));
    }
}
