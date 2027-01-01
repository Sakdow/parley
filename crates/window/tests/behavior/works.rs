//! The work of Claude on a ticket: one tab for each step, its result beside its part of the conversation.

use crate::{common::*, engine::Engine, sidebar::opened};
use demo::{Demo, Moment};
use protocol::{replica::Touch, *};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page,
    client::{Ask as _, News},
    go::{Go, Target},
};

/// Longer than the time to take back a step that starts again, or a merge.
const HOLD: Duration = Duration::from_secs(6);

fn id(text: &'static str) -> SharedString {
    text.into()
}

fn work(stage: &mut Stage) -> Work {
    replica(stage, |replica| replica.work_on(&"ticket_STORE-214".into()).cloned()).expect("the ticket has a work")
}

fn states(stage: &mut Stage) -> Vec<StepState> {
    work(stage).steps.iter().map(|step| step.state).collect()
}

fn tab(stage: &mut Stage, index: usize) {
    stage.click(("work-tabs", index));
    stage.wait(ANSWER);
}

fn pull(stage: &mut Stage) -> Pull {
    replica(stage, |replica| replica.pulls.get(&"pr_41".into()).cloned()).expect("the work opened a pull request")
}

/// The people who have the request.
fn asked(stage: &mut Stage) -> Vec<String> {
    let reviewers = pull(stage).reviewers.into_iter();
    reviewers.filter(|one| one.state == ReviewerState::Asked).map(|one| one.login).collect()
}

/// The first colleague that the question names.
fn reader(stage: &mut Stage) -> String {
    let pull = pull(stage);
    replica(stage, |replica| {
        let mut known = replica.readers_for(&pull).into_iter();
        known.find(|(login, _)| !replica.is_user(login)).map(|(login, _)| login)
    })
    .expect("a colleague can read it")
}

#[test]
fn the_plan_waits_and_one_key_goes_on() {
    let mut stage = open("step-plan");
    assert_eq!(states(&mut stage)[0], StepState::Asks);
    assert!(is_there(&mut stage, id("step-asks")));
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    assert_eq!(states(&mut stage)[..2], [StepState::Done, StepState::Running]);
}

#[test]
fn the_plan_says_when_the_work_is_done() {
    let mut stage = opened(Demo::on_tickets(), Page::Ticket("ticket_STORE-221".into()));
    tab(&mut stage, 1);
    assert!(label(&mut stage, "plan-criteria").contains("One click sends one receipt"));
}

#[test]
fn a_step_is_not_the_last_while_others_run_again() {
    let page = Page::Ticket("ticket_STORE-214".into());
    let (engine, mut stage) = Engine::open(Demo::on_ticket(Moment::Review), page);
    let mut work = work(&mut stage);
    let states = [StepState::Done, StepState::Asks].into_iter().chain(std::iter::repeat(StepState::Stale));
    work.steps.iter_mut().zip(states).for_each(|(step, state)| step.state = state);
    engine.put(&mut stage, Change::Work(Box::new(work)));
    assert_eq!(label(&mut stage, id("step-asks")), "Go on after Code?");
    assert_eq!(label(&mut stage, "go-on"), "Go on");
}

#[test]
fn a_question_in_the_middle_of_a_step_waits_for_the_user() {
    let mut stage = open("step-held");
    assert_eq!(states(&mut stage)[0], StepState::Running);
    assert_eq!(label(&mut stage, id("no-result")), "Planner waits for your answer.");
    stage.click(("choice", 0usize));
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, id("no-result")), "Planner is at it. The result comes here.");
}

#[test]
fn the_key_that_goes_on_stays_in_the_box_that_the_user_fills() {
    let mut stage = open("step-plan");
    stage.click(("step-part", 1usize));
    stage.click("add-step");
    stage.click(("steps-to-add", 0usize));
    stage.wait(ANSWER);
    stage.write("Names");
    stage.press("ctrl-enter");
    stage.wait(EFFECT);
    stage.wait(EFFECT);
    let work = work(&mut stage);
    assert_eq!((work.steps[0].state, work.steps[1].model.name.as_str()), (StepState::Asks, "Names"));
}

#[test]
fn a_new_step_opens_its_own_tab_while_claude_writes() {
    let mut stage = open("step-add");
    let thread = work(&mut stage).thread;
    let before = work(&mut stage).steps.len();
    // The client waits some milliseconds after an answer, so the new steps do not come at once.
    stage.update(|cx| drop(cx.ask(Query::Prompts)));
    stage.click(("steps-to-add", 0usize));
    assert_eq!(work(&mut stage).steps.len(), before);
    stage.update(|cx| cx.client().update(cx, |_, cx| cx.emit(News::Touch(Touch::Thread(thread)))));
    stage.wait(ANSWER);
    let steps = work(&mut stage).steps;
    let new = steps.iter().position(|step| step.model.name.is_empty()).expect("the new step has no name");
    assert_eq!(steps.len(), before + 1);
    let tab = stage.find(("work-tabs", new + 1)).expect("the step has a tab");
    assert_eq!(tab.selected(), Some(true));
}

#[test]
fn a_step_starts_again_while_the_user_reads_another_ticket() {
    let mut stage = open("step-redo");
    dispatch(&mut stage, Go(Target::Ticket("ticket_DOCS-37".into())));
    stage.wait(HOLD);
    assert_eq!(states(&mut stage)[1], StepState::Running);
}

#[test]
fn undo_keeps_the_step_from_another_page() {
    let mut stage = open("step-redo");
    let before = states(&mut stage);
    dispatch(&mut stage, Go(Target::Ticket("ticket_DOCS-37".into())));
    let undo = act(&mut stage).expect("the message stays");
    stage.click(undo);
    stage.wait(HOLD);
    assert_eq!(states(&mut stage), before);
}

#[test]
fn the_steps_of_an_ended_work_do_not_change() {
    let mut stage = open("step-later");
    assert!(is_there(&mut stage, "step-remove"));
    let id = work(&mut stage).id;
    command(&mut stage, Command::EndWork { work: id });
    assert!(!is_there(&mut stage, "step-remove"));
    assert_eq!(label(&mut stage, "no-result"), "It did not start.");
}

#[test]
fn a_step_goes_in_the_steps_of_the_user_once() {
    let mut stage = open("step-later");
    assert!(!is_there(&mut stage, "step-keep"), "the step is one of the app");
    stage.click("step-copy");
    stage.wait(ANSWER);
    let count = |stage: &mut Stage| replica(stage, |replica| replica.settings.crew.steps().len());
    let before = count(&mut stage);
    stage.click("step-keep");
    stage.wait(ANSWER);
    assert_eq!(count(&mut stage), before + 1);
    assert!(!is_there(&mut stage, "step-keep"));
    let kept = replica(&mut stage, |replica| replica.settings.crew.steps.last().cloned()).expect("the step is kept");
    assert!(!kept.prompt.trim().is_empty(), "the step has another id, so it takes the text of the app with it");
}

/// The code ran two times, and the guide after it is a step that changes files too.
fn corrected() -> Stage {
    let mut work = work(&mut open("step-review"));
    work.steps[3].model.gives = Gives::Code;
    let mut demo = Demo::on_ticket(Moment::Review);
    demo.put(Change::Work(Box::new(work)));
    let mut stage = opened(demo, Page::Ticket("ticket_STORE-214".into()));
    stage.wait(EFFECT);
    tab(&mut stage, 2);
    stage.wait(EFFECT);
    stage
}

#[test]
fn the_correction_of_a_step_does_not_follow_to_another_step() {
    let mut stage = corrected();
    assert_eq!(label(&mut stage, "change-part"), "Show only the correction");
    stage.click("change-part");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "change-part"), "Show the whole change");
    tab(&mut stage, 4);
    assert!(!is_there(&mut stage, "change-part"), "this step ran one time");
    tab(&mut stage, 2);
    assert_eq!(label(&mut stage, "change-part"), "Show only the correction", "the page left the correction");
}

#[test]
fn an_older_step_shows_its_part_and_the_way_back_to_claude() {
    let mut stage = open("step-review");
    assert!(is_there(&mut stage, id("step-works")));
    tab(&mut stage, 1);
    assert!(!is_there(&mut stage, id("step-works")));
    stage.click("go-to-now");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, id("step-works")));
}

#[test]
fn a_step_starts_again_after_the_time_to_take_it_back() {
    let mut stage = open("step-redo");
    let before = states(&mut stage);
    assert!(!is_there(&mut stage, id("step-away")), "the message box asks nothing while the step can come back");
    let now = "The version before. Claude does this step again now.";
    assert_eq!(label(&mut stage, "old-result"), now, "the page shows at once where Claude goes back");
    let undo = act(&mut stage).expect("the window says where Claude goes back");
    stage.click(undo);
    stage.wait(HOLD);
    assert_eq!(states(&mut stage), before);
    assert!(!is_there(&mut stage, "old-result"), "the page comes back with the step");
    stage.click("step-again");
    stage.wait(HOLD);
    let after = work(&mut stage);
    assert_eq!(after.steps[1].state, StepState::Running);
    assert_eq!(after.steps[2].state, StepState::Stale, "the tests are of the old code");
    assert_eq!(act(&mut stage), None, "the button leaves with the step");
}

#[test]
fn the_user_adds_a_step_and_takes_it_away() {
    let mut stage = open("step-add");
    let before = work(&mut stage).steps.len();
    assert_eq!(label(&mut stage, ("steps-to-add", 0usize)), "New step");
    stage.click(("steps-to-add", 1usize));
    stage.wait(ANSWER);
    assert_eq!(work(&mut stage).steps.len(), before + 1);
    stage.click("step-remove");
    stage.wait(ANSWER);
    assert_eq!(work(&mut stage).steps.len(), before);
}

#[test]
fn one_key_asks_a_colleague_to_read_the_pull_request() {
    let mut stage = open("step-pull");
    let question = label(&mut stage, id("step-asks"));
    assert!(question.starts_with("Who reads PR #41 before the merge?"), "{question}");
    let reader = reader(&mut stage);
    stage.press("ctrl-enter");
    stage.wait(EFFECT);
    assert_eq!(asked(&mut stage), [reader]);
    assert!(work(&mut stage).is_done());
    assert!(is_there(&mut stage, "merge-now"), "the user can still merge it");
}

#[test]
fn a_merge_comes_back_with_undo() {
    let mut stage = open("step-pull-merging");
    assert!(pull(&mut stage).review.end.is_some());
    stage.click("undo-merge");
    stage.wait(HOLD);
    assert_eq!(pull(&mut stage).state, PullState::Open);
    stage.click("merge-now");
    stage.wait(HOLD);
    stage.wait(EFFECT);
    assert_eq!(pull(&mut stage).state, PullState::Merged);
    assert!(work(&mut stage).is_done());
    let over = label(&mut stage, id("work-over"));
    assert!(over.starts_with("Merged into main"), "{over}");
}

#[test]
fn a_pull_request_that_nobody_reads_waits_after_the_work() {
    let mut stage = open("step-pull-later");
    assert!(work(&mut stage).is_done());
    assert_eq!(asked(&mut stage), [""; 0]);
    assert_eq!(label(&mut stage, id("work-over")), "PR #41 is open, nobody reads it");
    assert!(is_there(&mut stage, "merge-now"));
}

#[test]
fn the_result_asks_a_review_from_a_menu() {
    let mut stage = open("step-pull-readers");
    stage.click(("readers", 0usize));
    stage.wait(EFFECT);
    assert_eq!(asked(&mut stage).len(), 1);
    assert_eq!(states(&mut stage)[5], StepState::Asks, "the work still waits for the user");
}

#[test]
fn the_tab_of_the_ticket_can_show_all_the_steps() {
    let mut stage = open("step-ticket");
    assert!(is_there(&mut stage, id("step-away")));
    stage.click(("step-part", 1usize));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, id("step-works")));
    assert!(is_there(&mut stage, "field-assignee"), "the ticket stays at the right");
}

#[test]
fn the_ticket_keeps_what_claude_asked() {
    let mut stage = open("step-ticket");
    let thread = work(&mut stage).thread;
    let asked = replica(&mut stage, |replica| {
        let its = replica.decisions.values().filter(|one| one.thread.as_ref() == Some(&thread));
        let mut closed = its.filter(|one| one.answered_at.is_some());
        closed.find_map(|one| Some((one.id.clone(), one.question()?.0.to_string())))
    });
    let (question, words) = asked.expect("the user answered a question of the plan");
    let line = text(format!("ticket-asked-{question}"));
    stage.reach("ticket", line.clone());
    assert!(label(&mut stage, line).starts_with(&words));
}

#[test]
fn the_head_of_the_ticket_names_the_branch_of_the_work() {
    let mut stage = open("step-pull");
    let branch = pull(&mut stage).head.branch;
    assert_eq!(label(&mut stage, "ticket-branch"), branch);
}

#[test]
fn a_step_without_messages_says_it() {
    let mut stage = open("step-later");
    let words = label(&mut stage, id("step-quiet"));
    assert!(words.starts_with("Nothing was said about this step."), "{words}");
}

#[test]
fn an_event_opens_the_result_of_its_step() {
    let mut stage = open("step-all");
    let last = work(&mut stage).log.len() - 1;
    let told = label(&mut stage, ("did", last));
    assert!(told.starts_with("Found 1 problem"), "{told}");
    assert!(told.contains("Reviewer"), "the line says who did it: {told}");
    let test = work(&mut stage).log.iter().rposition(|event| event.step == "tests").expect("the tests ran");
    stage.scroll("log", -200.);
    stage.settle();
    stage.reach("log", ("did", test));
    // The line is whole on the screen, not under the message box.
    stage.scroll("log", 4.);
    stage.settle();
    stage.click(("did", test));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("test-run", 0usize)));
}

#[test]
fn the_tests_show_each_run() {
    let mut stage = open("step-tests");
    assert_eq!(label(&mut stage, ("test-run", 0usize)), "Before the change, 1 pass, 3 fail");
    assert_eq!(label(&mut stage, ("test-run", 2usize)), "Corrected version, 4 pass");
}

#[test]
fn the_agents_and_the_questions_open_beside_the_conversation_and_close() {
    let mut stage = open("step-review");
    for chip in ["work-agents", "work-questions"] {
        stage.click(id(chip));
        stage.wait(ANSWER);
        assert!(!is_there(&mut stage, id("step-result")), "{chip} takes the place of the result");
        stage.click(id(chip));
        stage.wait(ANSWER);
        assert!(is_there(&mut stage, id("step-result")), "what the Reviewer found stays while it reads again");
    }
}

#[test]
fn an_answer_beside_a_ticket_comes_back_with_the_ticket() {
    let mut stage = open("step-questions");
    let thread = work(&mut stage).thread;
    let question = replica(&mut stage, |replica| {
        let mut its = replica.decisions.values().filter(|one| one.thread.as_ref() == Some(&thread));
        its.find(|one| one.answered_at.is_some() && one.question().is_some()).map(|one| one.id.clone())
    });
    let question = question.expect("the user answered a question of the plan");
    stage.click(text(format!("question-{question}")));
    stage.wait(ANSWER);
    stage.click(text(format!("answer-{question}")));
    stage.write("Keep both forms for a week");
    stage.wait(ANSWER);

    dispatch(&mut stage, Go(Target::Ticket("ticket_DOCS-37".into())));
    stage.wait(ANSWER);
    dispatch(&mut stage, Go(Target::Ticket("ticket_STORE-214".into())));
    stage.wait(ANSWER);
    stage.click(id("work-questions"));
    stage.wait(ANSWER);
    stage.click(text(format!("question-{question}")));
    stage.wait(ANSWER);
    stage.click(text(format!("send-{question}")));
    stage.wait(HOLD);
    let answer = replica(&mut stage, |replica| replica.decisions[&question].shown_answer().cloned());
    assert_eq!(answer, Some(Answer::Choose { picked: Vec::new(), text: Some("Keep both forms for a week".into()) }));
}

#[test]
fn a_work_that_the_user_ends_can_go_on() {
    let mut stage = open("step-ended");
    assert!(work(&mut stage).is_left());
    assert!(!is_there(&mut stage, "agents"), "no agent works after the end");
    stage.click("reopen-work");
    stage.wait(ANSWER);
    assert!(!work(&mut stage).is_done());
}

#[test]
fn a_ticket_whose_work_the_user_ended_says_it_and_opens() {
    let mut stage = open("works");
    let (ended, working) = (id("work-ticket-ticket_STORE-221"), id("work-ticket-ticket_HELP-219"));
    let top = |stage: &mut Stage, row: &SharedString| stage.find(row.clone()).map(|row| row.bounds().top());
    assert!(top(&mut stage, &ended) < top(&mut stage, &working), "it waits for the user");
    assert_eq!(label(&mut stage, id("act-ticket_STORE-221")), "Read");
    command(&mut stage, Command::EndWork { work: "work_STORE-221".into() });
    stage.reach("works", ended.clone());
    assert!(top(&mut stage, &ended) > top(&mut stage, &working), "it waits for a start");
    assert!(label(&mut stage, ended).ends_with("You ended the work"));
    assert_eq!(label(&mut stage, id("act-ticket_STORE-221")), "Open");
}

#[test]
fn a_ticket_that_is_over_says_what_its_pull_request_asks() {
    let mut known = open("step-pull-later");
    let (work, pull) = (work(&mut known), pull(&mut known));
    let mut demo = Demo::on_ticket(Moment::Pull);
    demo.put(Change::Work(Box::new(work)));
    demo.put(Change::Pull(Box::new(Pull { mine: true, conflict: true, ..pull })));
    let mut stage = opened(demo, Page::Work);
    let row = id("work-ticket-ticket_STORE-214");
    stage.reach("works", row.clone());
    assert!(label(&mut stage, row).ends_with("Conflict with main"));
    assert_eq!(label(&mut stage, id("act-pr_41")), "Read");
}

/// The page Work with one more pull request of the user, which a thread sent.
fn sent(change: impl FnOnce(&mut Pull)) -> Stage {
    let mut demo = Demo::on_tickets();
    let mut pull = Pull { mine: true, requested: false, ..fixtures::pull("pr_sent") };
    change(&mut pull);
    let thread = Thread {
        workspace: "ws_support".into(),
        delivered: Some(pull.id.clone()),
        updated_at: Timestamp(i64::MAX / 2),
        ..fixtures::thread("th_sent")
    };
    demo.put(Change::Pull(Box::new(pull)));
    demo.put(Change::Thread(thread));
    let mut stage = opened(demo, Page::Work);
    stage.reach("works", id("work-thread-th_sent"));
    stage
}

#[test]
fn a_thread_says_what_its_pull_request_asks() {
    let mut stage = sent(|pull| pull.conflict = true);
    let row = label(&mut stage, id("work-thread-th_sent"));
    assert!(row.ends_with("Conflict with main"), "{row}");
    assert_eq!(label(&mut stage, id("act-pr_sent")), "Read");
}

#[test]
fn a_thread_says_that_the_merge_is_for_later() {
    let mut stage = sent(|pull| {
        let approved = Reviewer { login: "robin".into(), state: ReviewerState::Approved, at: None, old: false };
        pull.reviewers = vec![approved];
        pull.review.merge_later = pull.head.sha.clone();
    });
    let row = label(&mut stage, id("work-thread-th_sent"));
    assert!(row.ends_with("Approved, the merge is for later"), "{row}");
}

#[test]
fn a_review_that_asks_the_user_shows_its_question() {
    let mut demo = Demo::on_tickets();
    let mut pull = fixtures::pull("pr_asks");
    pull.review = Review { thread: Some("th_asks".into()), stage: ReviewStage::Running, ..Review::default() };
    let kind = ThreadKind::Review { pull: pull.id.clone() };
    let thread = Thread { workspace: "ws_support".into(), kind, ..fixtures::thread("th_asks") };
    demo.put(Change::Decision(fixtures::decision("ask_review", &thread)));
    demo.put(Change::Pull(Box::new(pull)));
    demo.put(Change::Thread(thread));
    let mut stage = opened(demo, Page::Work);
    stage.reach("works", id("work-pull-pr_asks"));
    let row = label(&mut stage, id("work-pull-pr_asks"));
    assert!(row.ends_with("Which one?"), "{row}");
    assert_eq!(label(&mut stage, id("act-pr_asks")), "Answer");
    stage.click(id("act-pr_asks"));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "question"), "the conversation of the review has the question");
}

#[test]
fn the_page_work_opens_a_ticket_and_starts_another() {
    let mut stage = open("works");
    stage.reach("works", id("act-ticket_DOCS-37"));
    stage.click(id("act-ticket_DOCS-37"));
    stage.wait(EFFECT);
    let started = |stage: &mut Stage| replica(stage, |replica| replica.work_on(&"ticket_DOCS-37".into()).is_some());
    assert!(!started(&mut stage), "nothing says which repository the ticket changes");
    stage.click("start-work");
    stage.click(("ticket-repos", 0usize));
    stage.press("escape");
    stage.click("start-work");
    stage.wait(EFFECT);
    assert!(started(&mut stage));
}

#[test]
fn the_count_of_the_steps_opens_a_step() {
    let mut stage = open("works-steps");
    let steps =
        |stage: &mut Stage| (0..20usize).filter(|at| is_there(stage, ("steps-ticket_STORE-221-menu", *at))).count();
    let all = replica(&mut stage, |replica| replica.work_on(&"ticket_STORE-221".into()).unwrap().steps.len());
    assert_eq!(steps(&mut stage), all + 1, "each step, then the ticket");
    let selected = |stage: &mut Stage, at: usize| {
        stage.find(("work-tabs", at)).expect("the page of the ticket is open").selected() == Some(true)
    };
    stage.click(("steps-ticket_STORE-221-menu", 0usize));
    stage.wait(EFFECT);
    assert!(selected(&mut stage, 1), "the first tab is the ticket, the second one is the first step");
}

#[test]
fn the_keyboard_opens_a_step() {
    let mut stage = open("works");
    let is_open = |stage: &mut Stage| is_there(stage, ("steps-ticket_STORE-221-menu", 0usize));
    stage.click(id("steps-ticket_STORE-221-count"));
    stage.wait(EFFECT);
    stage.press("escape");
    stage.wait(EFFECT);
    assert!(!is_open(&mut stage));
    stage.press("enter");
    stage.wait(EFFECT);
    assert!(is_open(&mut stage), "the count has the keyboard again");
    stage.press("enter");
    stage.wait(EFFECT);
    let tab = stage.find(("work-tabs", 1usize)).expect("the page of the ticket is open");
    assert_eq!(tab.selected(), Some(true));
}

#[test]
fn the_dots_follow_the_work() {
    let page = Page::Work;
    let (engine, mut stage) = Engine::open(Demo::on_ticket(Moment::Review), page);
    let count = |stage: &mut Stage| label(stage, id("steps-ticket_STORE-214-count"));
    let before = count(&mut stage);
    let mut work = work(&mut stage);
    let now = work.now().map(|step| step.key.clone()).expect("the work is at a step");
    let now = work.steps.iter().position(|step| step.key == now).unwrap();
    work.steps[now].state = StepState::Done;
    work.steps[now + 1].state = StepState::Running;
    engine.put(&mut stage, Change::Work(Box::new(work)));
    assert!(before.starts_with(&format!("Steps: {}/", now + 1)), "{before}");
    assert!(count(&mut stage).starts_with(&format!("Steps: {}/", now + 2)));
}
