//! "Ship": the plan that the user changes, the risks, the send, then what happened.

use crate::common::*;
use protocol::{Delivery, DeliveryKind, DeliveryState};
use stage::Stage;
use std::time::Duration;

const THREAD: &str = "th_bug";
const SENT: Duration = Duration::from_secs(5);
/// Longer than the time to take back a merge.
const HOLD: Duration = Duration::from_secs(6);

fn last(stage: &mut Stage) -> Option<Delivery> {
    replica(stage, |replica| replica.open[&THREAD.into()].deliveries.values().max_by_key(|one| one.at).cloned())
}

fn kinds(stage: &mut Stage) -> Vec<DeliveryKind> {
    last(stage).expect("a delivery").steps.iter().map(|step| step.kind).collect()
}

fn said(stage: &mut Stage) -> String {
    replica(stage, |replica| replica.open[&THREAD.into()].last_turn().map(|turn| turn.text.clone())).unwrap_or_default()
}

fn write(stage: &mut Stage, field: &'static str, text: &str) {
    stage.click((field, 0usize));
    stage.press("ctrl-a");
    stage.press("backspace");
    stage.write(text);
}

fn value(stage: &mut Stage, field: &'static str) -> String {
    stage.click((field, 0usize));
    stage.press("ctrl-a");
    stage.press("ctrl-c");
    clipboard(stage)
}

#[test]
fn nothing_leaves_before_the_click() {
    let mut stage = open("deliver");
    stage.wait(SENT);
    assert_eq!(last(&mut stage), None);
    stage.press("escape");
    stage.wait(SENT);
    assert!(!is_there(&mut stage, "deliver-sheet"));
    assert_eq!(last(&mut stage), None, "Escape only closes the sheet");
}

#[test]
fn only_the_chosen_steps_leave() {
    let mut stage = open("deliver");
    stage.click(("pull", 0usize));
    assert_eq!(stage.find("follow").unwrap().checked(), Some(false), "without a PR there is no CI to follow");
    stage.click(("parent", 0usize));
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(kinds(&mut stage), [DeliveryKind::Commit, DeliveryKind::Parent]);
}

#[test]
fn a_ship_on_an_open_pull_request_says_that_it_pushes() {
    let mut stage = open("deliver-again");
    assert_eq!(label(&mut stage, ("push", 0usize)), "Push to PR #4");
    assert_eq!(label(&mut stage, "deliver-now"), "Commit and push");
    stage.click(("push", 0usize));
    assert_eq!(label(&mut stage, "deliver-now"), "Commit");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(kinds(&mut stage), [DeliveryKind::Commit], "the commit stays here");

    let mut stage = open("deliver-again");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(kinds(&mut stage), [DeliveryKind::Commit, DeliveryKind::Push, DeliveryKind::Follow]);
}

#[test]
fn the_title_of_the_pull_request_follows_the_message_until_the_user_writes_it() {
    let mut stage = open("deliver");
    let message = "fix(search): read all the parts";
    write(&mut stage, "message", message);
    assert_eq!(value(&mut stage, "title"), message);

    write(&mut stage, "title", "fix: mine");
    write(&mut stage, "message", "fix: other");
    assert_eq!(value(&mut stage, "title"), "fix: mine");

    write(&mut stage, "message", "");
    stage.press("enter");
    stage.click("deliver-now");
    stage.wait(SENT);
    assert_eq!(last(&mut stage), None, "a commit needs a message");
}

#[test]
fn a_secret_stops_the_key_and_not_the_button() {
    let mut stage = open("deliver-secret");
    stage.press("enter");
    stage.wait(SENT);
    assert_eq!(last(&mut stage), None, "Enter does not send a secret");

    stage.click(("commit", 0usize));
    let left = label(&mut stage, ("risk", 0usize));
    assert!(
        left.starts_with("Tests ran at") && left.ends_with("before the last change"),
        "only the commit has it: {left}"
    );
    stage.click(("commit", 0usize));
    stage.click("deliver-now");
    stage.wait(ANSWER);
    assert!(last(&mut stage).is_some());
}

#[test]
fn a_secret_opens_at_its_line() {
    let mut stage = open("deliver-secret");
    stage.click(("solve", 0usize));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "deliver-sheet"));
    assert_eq!(last(&mut stage), None);
}

#[test]
fn claude_can_solve_a_risk_first() {
    let mut stage = open("deliver-risks");
    assert!(label(&mut stage, ("risk", 1usize)).starts_with("Conflict with main"));
    stage.click(("solve", 1usize));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "deliver-sheet"));
    let said = said(&mut stage);
    assert!(said.contains("main") && said.contains("search/page.ts"), "{said}");
    assert_eq!(last(&mut stage), None);
}

#[test]
fn the_steps_run_then_the_pull_request_has_a_link() {
    let mut stage = open("deliver-running");
    assert_eq!(label(&mut stage, ("sent", 0usize)), "Committed in nodes, 4f2a91c03b");
    assert!(!is_there(&mut stage, "open-pull"));

    stage.press("escape");
    stage.wait(Duration::from_millis(1_200));
    stage.in_window(|window, cx| {
        window.dispatch_action(Box::new(window::go::Open(window::go::Overlay::Deliver)), cx);
    });
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, ("sent", 2usize)), "PR #4 opened", "the delivery went on without the sheet");
    assert!(is_there(&mut stage, "open-pull"));

    stage.wait(SENT);
    assert_eq!(label(&mut stage, ("sent", 3usize)), "3 checks passed");
    stage.click("again");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "deliver-now"));
}

#[test]
fn the_sheet_takes_back_the_keyboard_of_a_button_that_leaves() {
    let mut stage = open("deliver");
    stage.in_window(|window, cx| window.blur(cx));
    stage.wait(ANSWER);
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(last(&mut stage).is_some(), "Enter is for the sheet, not for the message box behind it");
    stage.press("escape");
    assert!(!is_there(&mut stage, "deliver-sheet"));
}

#[test]
fn the_user_ships_again_while_the_checks_run() {
    let mut stage = open("deliver-running");
    assert!(!is_there(&mut stage, "again"), "the change itself still leaves");
    let mut stage = open("deliver-checks");
    assert!(last(&mut stage).is_some_and(|last| last.is_open() && !last.is_sending()));
    stage.click("again");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "deliver-now"));
}

#[test]
fn the_texts_of_a_plan_stay_until_they_leave() {
    let mut stage = open("deliver");
    let proposed = value(&mut stage, "message");
    write(&mut stage, "message", "fix(search): read all the parts");
    write(&mut stage, "body", "Each part has its own page.");
    let again = |stage: &mut Stage| {
        stage.press("escape");
        assert!(!is_there(stage, "deliver-sheet"));
        dispatch(stage, window::go::Open(window::go::Overlay::Deliver));
        stage.wait(ANSWER);
    };
    again(&mut stage);
    assert_eq!(value(&mut stage, "message"), "fix(search): read all the parts");
    assert_eq!(value(&mut stage, "title"), "fix(search): read all the parts", "the title followed the message");
    assert_eq!(value(&mut stage, "body"), "Each part has its own page.");

    write(&mut stage, "message", "fix(search): read them");
    assert_eq!(value(&mut stage, "title"), "fix(search): read them", "it still follows");

    stage.click("deliver-now");
    stage.press("escape");
    stage.wait(SENT);
    dispatch(&mut stage, window::go::Open(window::go::Overlay::Deliver));
    stage.wait(ANSWER);
    stage.click("again");
    stage.wait(ANSWER);
    assert_eq!(value(&mut stage, "message"), proposed, "the texts left with the change");
}

#[test]
fn a_failed_step_says_why_and_gives_a_new_plan() {
    let mut stage = open("deliver-failed");
    let push = last(&mut stage).unwrap().steps[1].clone();
    assert!(matches!(push.state, DeliveryState::Failed { .. }));
    assert!(label(&mut stage, ("sent", 1usize)).contains("[rejected]"));
    assert_eq!(label(&mut stage, ("sent", 2usize)), "Open PR");
    stage.click("again");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "deliver-now"), "the user decides about the second run");
}

#[test]
fn claude_corrects_a_red_check() {
    let mut stage = open("deliver-red");
    assert!(is_there(&mut stage, "open-pull") && is_there(&mut stage, ("link", 3usize)));
    stage.click("ask");
    stage.wait(ANSWER);
    let said = said(&mut stage);
    assert!(said.contains("integration / postgres"), "{said}");
}

#[test]
fn the_thread_shows_the_checks_and_claude_corrects_the_red_one() {
    let mut stage = open("chat-ci");
    assert!(!is_there(&mut stage, "deliver-sheet"));
    let failed = label(&mut stage, ("check", 1usize));
    assert!(failed.contains("integration / postgres") && failed.contains("Failed"), "{failed}");
    assert!(label(&mut stage, ("check", 2usize)).contains("Skipped"));
    let row = label(&mut stage, "thread-th_bug");
    assert!(row.ends_with("PR #4, CI failing"), "{row}");
    stage.click(("checks-fix", 4usize));
    stage.wait(ANSWER);
    let said = said(&mut stage);
    assert!(said.contains("integration / postgres") && said.contains("feature-4"), "{said}");
}

#[test]
fn the_thread_says_why_a_push_failed() {
    let mut stage = open("chat-push-failed");
    let push = label(&mut stage, ("delivery", 1usize));
    assert!(push.starts_with("Push nodes") && push.ends_with("behind its remote counterpart."), "{push}");
}

#[test]
fn the_checks_in_the_thread_follow_the_forge() {
    let mut stage = open("chat-ci-running");
    assert!(!is_there(&mut stage, ("check", 1usize)), "the checks of a pull request have one line");
    stage.click(("checks", 4usize));
    assert!(label(&mut stage, ("check", 1usize)).contains("Running"));
    assert!(!is_there(&mut stage, ("checks-fix", 4usize)), "nothing failed yet");
    stage.wait(SENT);
    for check in 0..3usize {
        let row = label(&mut stage, ("check", check));
        assert!(row.contains("Passed"), "{row}");
    }
    assert!(label(&mut stage, ("checks", 4usize)).contains("3 checks passed"));
    assert!(!label(&mut stage, "thread-th_bug").contains("CI"));
    assert!(!is_there(&mut stage, ("checks-fix", 4usize)));
}

#[test]
fn a_plan_without_a_forge_says_what_is_missing() {
    let mut stage = open("deliver-no-token");
    assert!(label(&mut stage, ("no-pull", 0usize)).contains("token"));
    assert!(!is_there(&mut stage, ("pull", 0usize)) && !is_there(&mut stage, "follow"));
    stage.click(("settings", 0usize));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "token"), "the settings show the token of the forge");
}

#[test]
fn what_a_colleague_says_of_the_pull_request_has_its_line_in_the_conversation() {
    let mut stage = open("chat-read");
    let said = label(&mut stage, "opinion-4-sacha");
    assert!(said.starts_with("Commented on PR #4") && said.contains("Sacha"), "{said}");
    let said = label(&mut stage, "opinion-4-camille");
    assert!(said.starts_with("Approved PR #4") && said.contains("Camille"), "{said}");
    stage.click("opinion-4-camille");
    assert!(is_there(&mut stage, "pull-about"), "the line opens the page of the pull request");
}

#[test]
fn a_merge_has_its_line_in_the_conversation_and_leads_to_the_pull_request() {
    let mut stage = open("chat-sent");
    let line = ("merged", 4usize);
    assert!(!is_there(&mut stage, line));
    moves(&mut stage);
    window::screens::merge(&mut stage);
    stage.wait(HOLD);
    frames(&mut stage, Duration::from_secs(2));
    let said = label(&mut stage, line);
    assert!(said.starts_with("Merged into "), "{said}");
    stage.click(line);
    assert!(is_there(&mut stage, "pull-about"), "the line opens the page of the pull request");
}
