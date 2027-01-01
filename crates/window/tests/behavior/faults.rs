//! "App errors": link a session, study an error, then answer its correction.

use crate::common::*;
use protocol::{Command, FaultId, FaultState, ThreadKind};
use stage::Stage;
use std::time::Duration;

const MEASURE: &str = "git.measure@crates/engine/src/lanes.rs";
const PANIC: &str = "panic@crates/window/src/panel/code/diff.rs:131";
const FORGE: &str = "forge.poll@crates/review/src/client.rs";
const MOVED: &str = "session.not_sent.not_found@crates/engine/src/effects.rs";
const STUDY: Duration = Duration::from_secs(3);

fn row(fault: &str) -> ui::prelude::ElementId {
    text(format!("fault-{fault}"))
}

fn state(stage: &mut Stage, fault: &str) -> FaultState {
    replica(stage, |replica| replica.faults[&FaultId::from(fault)].state)
}

/// The error that the user reads.
fn shows(stage: &mut Stage, fault: &str) -> bool {
    stage.find(row(fault)).is_some_and(|row| row.selected() == Some(true))
}

fn says(stage: &mut Stage, fault: &str, state: &str) -> bool {
    label(stage, row(fault)).ends_with(state)
}

fn click(stage: &mut Stage, id: impl Into<ui::prelude::ElementId>) {
    stage.click(id);
    stage.wait(ANSWER);
}

#[test]
fn a_linked_session_studies_the_worst_error() {
    let mut stage = open("faults-unlinked");
    assert!(is_there(&mut stage, "link") && !is_there(&mut stage, "linked"));
    assert!(shows(&mut stage, PANIC), "the page opens on the worst error");
    assert!(!is_there(&mut stage, "study"), "nobody can study without a session");

    // The button sends this command with the folder that the user picks.
    let source = "/home/you/dev/app".into();
    command(&mut stage, Command::LinkMaintainer { workspace: "ws_perso".into(), source });
    assert!(is_there(&mut stage, "linked"));
    assert_eq!(state(&mut stage, PANIC), FaultState::Studying, "the crash comes first");
    assert!(says(&mut stage, PANIC, "Claude looks for the cause"));

    stage.wait(STUDY);
    assert_eq!(state(&mut stage, PANIC), FaultState::Studied);
    assert!(says(&mut stage, PANIC, "Claude has a likely fix"));
}

#[test]
fn the_sidebar_keeps_the_errors_without_a_session() {
    let mut stage = open("faults-unlinked");
    assert_eq!(stage.find("faults").and_then(|row| row.selected()), Some(true));
    dispatch(&mut stage, window::go::OpenWork);
    assert!(is_there(&mut stage, "faults"), "an open error keeps its way in");
    assert!(is_there(&mut open("faults-unlinked-empty"), "faults"), "the page on the screen has its row");
}

#[test]
fn an_error_goes_from_the_study_to_its_correction() {
    let mut stage = open("faults-new");
    assert!(label(&mut stage, "state").starts_with("Not sorted"));
    assert!(!is_there(&mut stage, "fix"));

    stage.click("study");
    stage.wait(Duration::from_millis(900));
    assert!(label(&mut stage, "state").starts_with("Claude looks for the cause"));
    assert!(is_there(&mut stage, "session") && !is_there(&mut stage, "study"));
    stage.press("up");
    assert!(!shows(&mut stage, FORGE), "the keyboard survives the button");
    stage.press("down");

    stage.wait(STUDY);
    assert!(label(&mut stage, "state").starts_with("Claude has a likely fix"));
    assert!(is_there(&mut stage, ("diff-file", 0usize)));
    let waiting = replica(&mut stage, |replica| replica.decisions.values().filter(|one| one.is_open()).count());

    stage.click("fix");
    stage.wait(EFFECT);
    stage.wait(ANSWER);
    assert_eq!(state(&mut stage, FORGE), FaultState::Fixing);
    let thread = replica(&mut stage, |replica| replica.faults[&FaultId::from(FORGE)].thread.clone()).unwrap();
    let kind = replica(&mut stage, |replica| replica.threads[&thread].kind.clone());
    assert_eq!(kind, ThreadKind::Work);
    assert!(!is_there(&mut stage, "fault"), "the window shows the new conversation");
    let left = replica(&mut stage, |replica| replica.decisions.values().filter(|one| one.is_open()).count());
    assert_eq!(left, waiting, "the page already closed the notification of this error");

    stage.press("alt-left");
    stage.wait(ANSWER);
    assert!(label(&mut stage, "state").starts_with("Claude fixes it"));
    assert!(is_there(&mut stage, "open-fix"));
}

#[test]
fn a_refused_fix_leaves_the_cause() {
    let mut stage = open("faults");
    assert!(shows(&mut stage, MEASURE) && is_there(&mut stage, "fix"));
    click(&mut stage, "refuse");
    assert!(shows(&mut stage, MEASURE), "the error stays under the eyes");
    assert!(!is_there(&mut stage, "fix") && !is_there(&mut stage, ("diff-file", 0usize)));
    assert!(says(&mut stage, MEASURE, "From the app"), "{}", label(&mut stage, row(MEASURE)));
    assert!(is_there(&mut stage, "study"), "a new study can find another one");
}

#[test]
fn a_study_can_find_nothing() {
    let mut stage = open("faults-none-found");
    assert!(label(&mut stage, "state").starts_with("Cause not found"));
    assert!(is_there(&mut stage, "study") && is_there(&mut stage, "session") && !is_there(&mut stage, "fix"));
}

#[test]
fn the_notification_opens_the_right_error() {
    let mut stage = open("faults-notice");
    assert!(!is_there(&mut stage, "fault"));
    stage.click("read");
    stage.wait(ANSWER);
    assert!(shows(&mut stage, PANIC));
    assert!(!is_there(&mut stage, "read"), "the notification is gone");
}

#[test]
fn the_keyboard_is_enough() {
    let mut stage = open("faults");
    assert!(shows(&mut stage, MEASURE));
    assert!(label(&mut stage, "place").contains("lanes.rs:212"));
    stage.press("down");
    assert!(label(&mut stage, "place").contains("bridge.rs:74"));
    stage.press("up");
    stage.press("up");
    assert!(shows(&mut stage, MEASURE), "the first one has nothing before it");
}

#[test]
fn the_place_opens_the_source() {
    let mut stage = open("faults-crash");
    click(&mut stage, "place");
    assert!(!is_there(&mut stage, "fault"), "the page Code takes the place");
    stage.press("alt-left");
    stage.wait(ANSWER);
    assert!(shows(&mut stage, PANIC), "the way back is the same error");
}

#[test]
fn an_ignored_error_comes_back() {
    let mut stage = open("faults-crash");
    click(&mut stage, "ignore");
    assert_eq!(state(&mut stage, PANIC), FaultState::Ignored);
    assert_eq!(label(&mut stage, "ignore"), "Bring it back");
    assert!(shows(&mut stage, PANIC) && says(&mut stage, PANIC, "Ignored"));
    let undo = act(&mut stage).expect("the message has a button");
    click(&mut stage, undo);
    assert_ne!(state(&mut stage, PANIC), FaultState::Ignored);
}

#[test]
fn an_error_marked_fixed_can_come_back() {
    let mut stage = open("faults");
    click(&mut stage, "fixed");
    assert_eq!(state(&mut stage, MEASURE), FaultState::Fixed);
    assert_eq!(label(&mut stage, "fixed"), "It came back");
    assert!(!is_there(&mut stage, "ignore"), "a fixed error has nothing to ignore");
    click(&mut stage, "fixed");
    assert_eq!(state(&mut stage, MEASURE), FaultState::Studying, "the linked session studies it again");
    assert_eq!(label(&mut stage, "fixed"), "Mark as fixed");
}

/// Its creature bursts over the page, which answers all the time.
#[test]
fn an_error_corrected_on_the_page_leaves_it_ready() {
    let mut stage = open("faults");
    moves(&mut stage);
    for expected in [FaultState::Fixed, FaultState::Studying, FaultState::Fixed] {
        stage.click("fixed");
        frames(&mut stage, Duration::from_millis(120));
        assert_eq!(state(&mut stage, MEASURE), expected, "a click in the middle of the burst works");
    }
    frames(&mut stage, Duration::from_secs(2));
    assert_eq!(label(&mut stage, "fixed"), "It came back");
}

#[test]
fn the_copy_has_the_error_and_its_correction() {
    let mut stage = open("faults");
    stage.click("copy");
    assert_eq!(label(&mut stage, "copy"), "Copied");
    let text = clipboard(&mut stage);
    assert!(text.starts_with("# The size of a turn is not known"), "{text}");
    assert!(text.contains("```diff"));
    stage.wait(Duration::from_secs(3));
    assert_eq!(label(&mut stage, "copy"), "Copy error");
}

#[test]
fn the_user_says_where_an_error_comes_from() {
    let mut stage = open("faults");
    assert!(says(&mut stage, MOVED, "Not from the app: Moved folder"), "{}", label(&mut stage, row(MOVED)));
    stage.click(row(MOVED));
    assert!(is_there(&mut stage, "is-app") && !is_there(&mut stage, "is-outside"));
    click(&mut stage, "is-app");
    let verdict = replica(&mut stage, |replica| replica.faults[&FaultId::from(MOVED)].verdict.clone());
    assert!(verdict.is_some_and(|verdict| verdict.app && verdict.by_user));
    assert!(!is_there(&mut stage, "is-app"));
}

#[test]
fn no_error_is_good_news() {
    let mut stage = open("faults-empty");
    assert!(is_there(&mut stage, "no-fault") && !is_there(&mut stage, "fault"));
}

#[test]
fn the_link_can_stop() {
    let mut stage = open("faults");
    stage.click("linked");
    let none = item(&mut stage, "linked-menu", "No session");
    click(&mut stage, none);
    assert!(is_there(&mut stage, "link"));
    assert!(is_there(&mut stage, row(MEASURE)), "the list stays");
}
