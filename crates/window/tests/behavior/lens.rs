//! The panel beside the thread: a subject opens it, the same click, Escape or its button hides it, and it keeps
//! a history.

use crate::common::{ANSWER, dispatch, is_there, label, open, shows_code};
use window::go::{Go, Target};

#[test]
fn a_subject_opens_the_panel_and_a_second_click_hides_it() {
    let mut stage = open("thread");
    assert_eq!(label(&mut stage, ("subject", 0usize)), "Code");
    assert!(!shows_code(&mut stage));

    stage.click(("subject", 0usize));
    stage.wait(ANSWER);
    assert!(shows_code(&mut stage));
    assert_eq!(label(&mut stage, "lens-title"), "Code");

    stage.click(("subject", 0usize));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "lens-title"));
    assert!(is_there(&mut stage, "send"), "the thread keeps its place");
}

#[test]
fn escape_and_the_close_button_hide_the_panel() {
    let mut stage = open("thread");
    stage.click(("subject", 0usize));
    stage.wait(ANSWER);
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "lens-title"), "the panel has the keyboard, so Escape hides it");

    stage.click(("subject", 0usize));
    stage.wait(ANSWER);
    stage.click("close-panel");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "lens-title"));
}

#[test]
fn the_cross_of_the_last_subject_hides_it_with_the_panel_and_a_link_brings_it_back() {
    let mut stage = open("thread");
    stage.click(("subject", 0usize));
    stage.wait(ANSWER);
    stage.click(("close-subject", 0usize));
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, ("subject", 0usize)), "Questions");
    assert_eq!(label(&mut stage, "lens-title"), "Questions", "the next subject takes its place");
    stage.hover(("subject", 0usize));
    stage.click(("close-subject", 0usize));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "lens-title"), "nothing is left, so the panel hides");
    let file = Target::File { repo: "repo_nodes".into(), path: "search/db.ts".into(), line: Some(12) };
    dispatch(&mut stage, Go(file));
    assert!(shows_code(&mut stage));
    assert_eq!(label(&mut stage, ("subject", 0usize)), "Code");
}

#[test]
fn a_link_opens_the_panel_on_its_file() {
    let mut stage = open("thread");
    let file = Target::File { repo: "repo_nodes".into(), path: "search/db.ts".into(), line: Some(12) };
    dispatch(&mut stage, Go(file));
    assert!(shows_code(&mut stage));
}

#[test]
fn back_and_forward_walk_the_subjects() {
    let mut stage = open("thread");
    stage.click(("subject", 0usize));
    stage.wait(ANSWER);
    dispatch(&mut stage, Go(Target::Pull { pull: "pr_7".into(), path: None, line: None }));
    assert_eq!(label(&mut stage, "lens-title"), "PR #7");

    stage.click("lens-back");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "lens-title"), "Code");
    stage.click("lens-forward");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "lens-title"), "PR #7");
}

#[test]
fn each_thread_keeps_its_own_panel() {
    let mut stage = open("thread");
    stage.click(("subject", 0usize));
    stage.wait(ANSWER);
    dispatch(&mut stage, Go(Target::Thread("th_readme".into())));
    assert!(!is_there(&mut stage, "lens-title"), "another thread opens without the panel");
    dispatch(&mut stage, Go(Target::Thread("th_bug".into())));
    assert!(shows_code(&mut stage), "the first thread shows its panel again");
}

#[test]
fn a_file_beside_the_thread_folds_the_explorer_and_its_button_brings_it_back() {
    let mut stage = open("thread");
    let file = Target::File { repo: "repo_nodes".into(), path: "search/db.ts".into(), line: None };
    dispatch(&mut stage, Go(file));
    assert!(!is_there(&mut stage, "explorer"));
    stage.click("toggle-files");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "explorer"));
}

#[test]
fn the_arrows_walk_the_changed_files() {
    let mut stage = open("thread");
    let file = Target::File { repo: "repo_nodes".into(), path: "search/db.ts".into(), line: None };
    dispatch(&mut stage, Go(file));
    assert_eq!(label(&mut stage, "path"), "search/db.ts. Recent files");
    stage.click("changed-file-next");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "path"), "search/page.ts. Recent files");
    stage.press("shift-f7");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "path"), "search/db.ts. Recent files");
}
