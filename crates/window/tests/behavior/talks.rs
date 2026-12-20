//! The overview of a pull request before its review: what people wrote on it, and the answers of the user.

use crate::common::{ANSWER, EFFECT, dispatch, is_there, label, open};
use stage::Stage;
use ui::prelude::ElementId;
use window::go::TogglePanel;

/// The ids of the demo: 9001 is the first remark on the pull request, 9508 the first answer of the user.
const FIRST: usize = 9_001;
const ANSWERED: usize = 9_508;

fn click(stage: &mut Stage, id: impl Into<ElementId>) {
    stage.click(id);
    stage.wait(ANSWER);
}

/// The forge takes the answer, then the window reads the discussion again.
fn send(stage: &mut Stage) {
    stage.press("ctrl-enter");
    stage.wait(EFFECT);
    stage.wait(ANSWER);
}

fn diff_tab() -> ElementId {
    ElementId::NamedInteger("pull-view".into(), 0)
}

#[test]
fn the_overview_shows_who_wrote_and_keeps_the_panel_closed() {
    let mut stage = open("review-mine");
    assert!(!is_there(&mut stage, diff_tab()), "the panel stays closed");
    assert_eq!(label(&mut stage, ("talk-place", 1usize)), "pages/split.py ligne 14");
    assert!(label(&mut stage, ("remark", FIRST)).starts_with("sacha a écrit"));

    click(&mut stage, "see-diff");
    assert!(is_there(&mut stage, "diff"), "the diff opens beside the overview");
    assert!(!is_there(&mut stage, "pull-info"));
}

#[test]
fn the_panel_key_opens_the_diff_beside_the_overview() {
    let mut stage = open("review-mine");
    dispatch(&mut stage, TogglePanel);
    assert!(is_there(&mut stage, "diff"));
    dispatch(&mut stage, TogglePanel);
    assert!(!is_there(&mut stage, diff_tab()), "the panel closes");
}

#[test]
fn the_review_starts_from_the_overview() {
    let mut stage = open("review-mine");
    click(&mut stage, "start-review");
    assert!(is_there(&mut stage, "launch"), "the objectives open");
}

#[test]
fn a_resolved_discussion_opens_on_demand() {
    let mut stage = open("review-talks");
    let resolved = FIRST + 4;
    assert!(!is_there(&mut stage, ("remark", resolved)));
    click(&mut stage, ("talk-fold", 3usize));
    assert!(is_there(&mut stage, ("remark", resolved)));
}

#[test]
fn an_answer_goes_under_its_line_and_the_box_closes() {
    let mut stage = open("review-answer");
    send(&mut stage);
    assert!(label(&mut stage, ("remark", ANSWERED)).starts_with("you a écrit : Le modèle accepte"));
    assert!(!is_there(&mut stage, "send-answer"), "the box closes");
}

#[test]
fn an_answer_to_the_conversation_names_the_person() {
    let mut stage = open("review-talks");
    click(&mut stage, ("talk-reply", 5usize));
    stage.write("Merci, c’est corrigé.");
    send(&mut stage);
    assert_eq!(label(&mut stage, ("remark", ANSWERED)), "you a écrit : @camille Merci, c’est corrigé.");
}

#[test]
fn a_refused_answer_keeps_its_text_and_says_why() {
    let mut stage = open("review-answer-refused");
    assert!(label(&mut stage, "answer-error").contains("la ligne a changé"));
    assert!(is_there(&mut stage, "send-answer"), "the box stays open");
    assert!(!is_there(&mut stage, ("remark", ANSWERED)));
}

#[test]
fn a_discussion_that_the_forge_does_not_give_can_be_read_again() {
    let mut stage = open("review-talks-failed");
    assert!(is_there(&mut stage, "talks-retry"));
}

#[test]
fn the_comments_of_the_panel_gather_the_drafts_and_what_people_wrote() {
    let mut stage = open("review-comments");
    let camille = ("remark", FIRST);
    assert!(is_there(&mut stage, camille), "the comment outside the code comes first");
    assert!(is_there(&mut stage, "comment"), "the user writes on the pull request from here");

    click(&mut stage, ElementId::NamedInteger("comments-filter".into(), 1));
    assert!(!is_there(&mut stage, camille), "the drafts leave out the forge");
    assert!(is_there(&mut stage, "general"), "the general message of the review is a draft");

    click(&mut stage, ElementId::NamedInteger("comments-filter".into(), 2));
    assert!(!is_there(&mut stage, camille) && !is_there(&mut stage, "general"), "the user wrote nothing");

    click(&mut stage, ElementId::NamedInteger("comments-filter".into(), 3));
    assert!(is_there(&mut stage, camille));
}
