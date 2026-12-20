//! « Erreurs de l’app »: link a session, study an error, then correct it in a thread.

use crate::common::*;
use protocol::{Command, FaultId, FaultState, ThreadKind};
use std::time::Duration;

const MEASURE: &str = "git.measure@crates/engine/src/lanes.rs";
const PANIC: &str = "panic@crates/window/src/panel/code/diff.rs:131";
const FORGE: &str = "forge.poll@crates/review/src/client.rs";
const MOVED: &str = "session.not_sent.not_found@crates/engine/src/effects.rs";
const STUDY: Duration = Duration::from_secs(3);

fn row(fault: &str) -> ui::prelude::ElementId {
    text(format!("fault-{fault}"))
}

fn state(stage: &mut stage::Stage, fault: &str) -> FaultState {
    replica(stage, |replica| replica.faults[&FaultId::from(fault)].state)
}

#[test]
fn a_linked_session_studies_the_worst_error() {
    let mut stage = open("faults-unlinked");
    assert!(is_there(&mut stage, "link") && !is_there(&mut stage, "unlink"));
    assert!(!is_there(&mut stage, text(format!("act-{PANIC}"))), "nobody can study without a session");

    // The button sends this command with the folder that the user picks.
    let source = "/home/you/dev/app".into();
    command(&mut stage, Command::LinkMaintainer { workspace: "ws_perso".into(), source });
    assert!(is_there(&mut stage, "unlink") && is_there(&mut stage, "source"));
    assert_eq!(state(&mut stage, PANIC), FaultState::Studying, "the crash comes first");
    assert!(label(&mut stage, row(PANIC)).ends_with("Claude l’étudie"));

    stage.wait(STUDY);
    assert_eq!(state(&mut stage, PANIC), FaultState::Studied);
    assert!(label(&mut stage, row(PANIC)).ends_with("Correction probable"));
}

#[test]
fn an_error_goes_from_the_study_to_its_correction() {
    let mut stage = open("faults-new");
    assert_eq!(label(&mut stage, "state"), "Pas encore étudiée");
    assert!(!is_there(&mut stage, "fix"));

    stage.click("study");
    stage.wait(Duration::from_millis(900));
    assert_eq!(label(&mut stage, "state"), "Claude l’étudie");
    assert!(is_there(&mut stage, "session") && !is_there(&mut stage, "study"));
    stage.press("alt-up");
    assert!(label(&mut stage, "place").contains("diff.rs:131"), "the keyboard survives the button");
    stage.press("alt-down");

    stage.wait(STUDY);
    assert_eq!(label(&mut stage, "state"), "Correction probable");
    assert!(is_there(&mut stage, ("diff-file", 0usize)));
    let waiting = replica(&mut stage, |replica| replica.decisions.values().filter(|one| one.is_open()).count());

    stage.click("fix");
    stage.wait(EFFECT);
    stage.wait(ANSWER);
    assert_eq!(state(&mut stage, FORGE), FaultState::Fixing);
    let thread = replica(&mut stage, |replica| replica.faults[&FaultId::from(FORGE)].thread.clone()).unwrap();
    let kind = replica(&mut stage, |replica| replica.threads[&thread].kind.clone());
    assert_eq!(kind, ThreadKind::Work);
    assert!(!is_there(&mut stage, "fault"), "the window shows the new thread");
    let left = replica(&mut stage, |replica| replica.decisions.values().filter(|one| one.is_open()).count());
    assert_eq!(left, waiting, "the page already closed the notification of this error");

    stage.press("alt-left");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "state"), "Correction en cours");
    assert!(is_there(&mut stage, "open-fix"));
}

#[test]
fn a_study_can_find_nothing() {
    let mut stage = open("faults-none-found");
    assert_eq!(label(&mut stage, "state"), "Cause non trouvée");
    assert!(is_there(&mut stage, "study") && is_there(&mut stage, "session") && !is_there(&mut stage, "fix"));
}

#[test]
fn the_notification_opens_the_right_error() {
    let mut stage = open("faults-notice");
    assert!(!is_there(&mut stage, "fault"));
    stage.click("read");
    stage.wait(ANSWER);
    assert!(label(&mut stage, "place").contains("diff.rs:131"), "{}", label(&mut stage, "place"));
    assert!(!is_there(&mut stage, "read"), "the notification is gone");
}

#[test]
fn the_keyboard_is_enough() {
    let mut stage = open("faults");
    stage.press("down");
    assert_eq!(stage.find(row(MEASURE)).and_then(|row| row.selected()), Some(true));
    stage.press("down");
    stage.press("up");
    stage.press("enter");
    assert!(label(&mut stage, "place").contains("lanes.rs:212"));
    stage.press("alt-down");
    assert!(label(&mut stage, "place").contains("bridge.rs:74"));
    stage.press("alt-up");
    stage.press("alt-up");
    assert!(label(&mut stage, "place").contains("lanes.rs:212"), "the first one has nothing before it");
    stage.press("escape");
    assert!(is_there(&mut stage, "fault-list") && !is_there(&mut stage, "fault"));
}

#[test]
fn the_place_opens_the_source() {
    let mut stage = open("faults-detail");
    stage.click("place");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "fault"), "the Code panel takes the page");
    stage.press("alt-left");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "fault"), "the way back is the same error");
}

#[test]
fn an_ignored_error_is_folded_and_comes_back() {
    let mut stage = open("faults-detail");
    stage.click("ignore");
    stage.wait(ANSWER);
    assert_eq!(state(&mut stage, MEASURE), FaultState::Ignored);
    assert_eq!(label(&mut stage, "ignore"), "Ne plus ignorer");
    stage.press("escape");
    assert!(!is_there(&mut stage, row(MEASURE)));
    stage.click("ignored");
    assert!(is_there(&mut stage, row(MEASURE)) && is_there(&mut stage, row(FORGE)));
}

#[test]
fn an_error_marked_fixed_is_folded_and_opens_again() {
    const WAIT: &str = "terminal.wait@crates/terminal/src/run.rs";
    let mut stage = open("faults-detail");
    stage.click("fixed");
    stage.wait(ANSWER);
    assert_eq!(state(&mut stage, MEASURE), FaultState::Fixed);
    assert_eq!(label(&mut stage, "fixed"), "Rouvrir");
    assert!(!is_there(&mut stage, "ignore"), "a fixed error has nothing to ignore");
    stage.press("escape");
    assert!(!is_there(&mut stage, row(MEASURE)));
    stage.click("fixed-group");
    assert!(is_there(&mut stage, row(MEASURE)) && is_there(&mut stage, row(WAIT)));
    stage.click(row(MEASURE));
    stage.click("fixed");
    stage.wait(ANSWER);
    assert_eq!(state(&mut stage, MEASURE), FaultState::Studying, "the linked session studies it again");
    assert_eq!(label(&mut stage, "fixed"), "Marquer comme corrigée");
}

#[test]
fn the_copy_has_the_error_and_its_correction() {
    let mut stage = open("faults-detail");
    stage.click("copy");
    assert_eq!(label(&mut stage, "copy"), "Erreur copiée");
    let text = clipboard(&mut stage);
    assert!(text.starts_with("# The size of a turn is not known"), "{text}");
    assert!(text.contains("```diff"));
    stage.wait(Duration::from_secs(3));
    assert_eq!(label(&mut stage, "copy"), "Copier l’erreur");
}

#[test]
fn the_user_says_where_an_error_comes_from() {
    let mut stage = open("faults");
    assert!(label(&mut stage, row(MOVED)).ends_with("Dossier déplacé"), "{}", label(&mut stage, row(MOVED)));
    stage.click(row(MOVED));
    assert!(is_there(&mut stage, "is-app") && !is_there(&mut stage, "is-outside"));
    stage.click("is-app");
    stage.wait(ANSWER);
    let verdict = replica(&mut stage, |replica| replica.faults[&FaultId::from(MOVED)].verdict.clone());
    assert!(verdict.is_some_and(|verdict| verdict.app && verdict.by_user));
    assert!(is_there(&mut stage, "is-outside") && !is_there(&mut stage, "is-app"));
}

#[test]
fn no_error_is_good_news() {
    let mut stage = open("faults-empty");
    assert!(is_there(&mut stage, "no-fault") && !is_there(&mut stage, "fault-list"));
}

#[test]
fn the_link_can_stop() {
    let mut stage = open("faults");
    stage.click("unlink");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "link"));
    assert!(is_there(&mut stage, row(MEASURE)), "the list stays");
}
