//! « Livrer »: the plan that the user changes, the risks, the send, then what happened.

use crate::common::*;
use protocol::{Delivery, DeliveryKind, DeliveryState};
use stage::Stage;
use std::time::Duration;

const THREAD: &str = "th_bug";
const SENT: Duration = Duration::from_secs(5);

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
fn the_title_of_the_pull_request_follows_the_message_until_the_user_writes_it() {
    let mut stage = open("deliver");
    stage.click(("read", 0usize));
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
    assert!(label(&mut stage, ("risk", 0usize)).starts_with("Aucun test"), "the secret leaves only with the commit");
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
    assert!(label(&mut stage, ("risk", 1usize)).starts_with("Conflit avec main"));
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
    assert_eq!(label(&mut stage, ("sent", 0usize)), "Commit fait dans nodes, 4f2a91c03b");
    assert!(!is_there(&mut stage, "open-pull"));

    stage.press("escape");
    stage.wait(Duration::from_millis(1_200));
    stage.in_window(|window, cx| {
        window.dispatch_action(Box::new(window::go::Open(window::go::Overlay::Deliver)), cx);
    });
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, ("sent", 2usize)), "PR #4 ouverte", "the delivery went on without the sheet");
    assert!(is_there(&mut stage, "open-pull") && !is_there(&mut stage, "again"));

    stage.wait(SENT);
    assert_eq!(label(&mut stage, ("sent", 3usize)), "3 checks passés");
    stage.click("again");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "deliver-now"));
}

#[test]
fn a_failed_step_says_why_and_gives_a_new_plan() {
    let mut stage = open("deliver-failed");
    let push = last(&mut stage).unwrap().steps[1].clone();
    assert!(matches!(push.state, DeliveryState::Failed { .. }));
    assert!(label(&mut stage, ("sent", 1usize)).contains("[rejected]"));
    assert_eq!(label(&mut stage, ("sent", 2usize)), "Ouverture de la PR");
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
    assert!(failed.contains("integration / postgres") && failed.contains("Échec"), "{failed}");
    assert!(label(&mut stage, ("check", 2usize)).contains("Ignoré"));
    let row = label(&mut stage, "thread-th_bug");
    assert!(row.ends_with("PR #4, CI en échec"), "{row}");
    stage.click(("checks-fix", 4usize));
    stage.wait(ANSWER);
    let said = said(&mut stage);
    assert!(said.contains("integration / postgres") && said.contains("feature-4"), "{said}");
}

#[test]
fn the_checks_in_the_thread_follow_the_forge() {
    let mut stage = open("chat-ci-running");
    assert!(label(&mut stage, ("check", 1usize)).contains("En cours"));
    assert!(!is_there(&mut stage, ("checks-fix", 4usize)), "nothing failed yet");
    stage.wait(SENT);
    for check in 0..3usize {
        let row = label(&mut stage, ("check", check));
        assert!(row.contains("Réussi"), "{row}");
    }
    assert!(!label(&mut stage, "thread-th_bug").contains("CI"));
    assert!(!is_there(&mut stage, ("checks-fix", 4usize)));
}

#[test]
fn a_plan_without_a_forge_says_what_is_missing() {
    let mut stage = open("deliver-no-token");
    assert!(label(&mut stage, ("no-pull", 0usize)).contains("jeton"));
    assert!(!is_there(&mut stage, ("pull", 0usize)) && !is_there(&mut stage, "follow"));
    stage.click(("settings", 0usize));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "token"), "the settings show the token of the forge");
}
