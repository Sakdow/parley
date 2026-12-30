//! The discussion of a pull request: what people wrote on it, and the answers of the user.

use crate::{
    common::{ANSWER, EFFECT, is_there, label, open},
    engine::{Does, Engine},
};
use demo::{Demo, NOW};
use protocol::{Query, wire::ToEngine};
use stage::Stage;
use ui::prelude::ElementId;
use window::Page;

/// The ids of the demo: 9001 is the first remark on the pull request, 9508 the first answer of the user. The first
/// comment on a pull request without a discussion is 9500.
const FIRST: usize = 9_001;
const ANSWERED: usize = 9_508;
const ALONE: usize = 9_500;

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

#[test]
fn the_page_of_the_user_shows_who_wrote() {
    let mut stage = open("review-mine");
    assert!(label(&mut stage, ("remark", FIRST)).starts_with("sacha wrote"));
    assert!(!is_there(&mut stage, "diff"));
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
    assert!(label(&mut stage, ("remark", ANSWERED)).starts_with("you wrote: The model takes"));
    assert!(!is_there(&mut stage, "send-answer"), "the box closes");
}

#[test]
fn an_answer_to_the_conversation_names_the_person() {
    let mut stage = open("review-talks");
    click(&mut stage, ("talk-reply", 5usize));
    stage.write("Merci, c’est corrigé.");
    send(&mut stage);
    assert_eq!(label(&mut stage, ("remark", ANSWERED)), "you wrote: @camille Merci, c’est corrigé.");
}

#[test]
fn a_refused_answer_keeps_its_text_and_says_why() {
    let mut stage = open("review-answer-refused");
    assert!(label(&mut stage, "write-foot").contains("the line changed"));
    assert!(is_there(&mut stage, "send-answer"), "the box stays open");
    assert!(!is_there(&mut stage, ("remark", ANSWERED)));
    click(&mut stage, "drop-answer");
    assert!(!is_there(&mut stage, "send-answer"));
}

#[test]
fn a_discussion_that_the_forge_does_not_give_can_be_read_again() {
    let mut stage = open("review-talks-failed");
    assert!(is_there(&mut stage, "talks-retry"));
}

#[test]
fn a_comment_goes_on_the_pull_request() {
    let mut stage = open("review-merge");
    click(&mut stage, "write-comment");
    stage.write("Ready for the release.");
    send(&mut stage);
    assert_eq!(label(&mut stage, ("remark", ALONE)), "you wrote: Ready for the release.");
}

#[test]
fn an_answer_that_left_shows_even_when_the_next_reading_fails() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Review("pr_4".into()));
    stage.scroll("pull-about", 900.);
    click(&mut stage, ("talk-answer", 1usize));
    assert_eq!(label(&mut stage, "talks-waiting"), "2 to answer");
    engine.on.set(|frame| match frame {
        ToEngine::Query { query: Query::Talks { .. }, .. } => Does::Refuses,
        _ => Does::Answers,
    });
    stage.write("The model takes 8,000 tokens.");
    send(&mut stage);
    engine.pass(&mut stage, EFFECT);
    assert!(!is_there(&mut stage, "send-answer"), "the box closes");
    assert_eq!(label(&mut stage, "talks-waiting"), "1 to answer");
    let mine = NOW.0 as usize;
    assert!(label(&mut stage, ("remark", mine)).ends_with("wrote: The model takes 8,000 tokens."));
}

#[test]
fn an_answer_is_free_again_when_the_engine_stops_before_it_says_where_it_is() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Review("pr_4".into()));
    stage.scroll("pull-about", 900.);
    click(&mut stage, ("talk-answer", 1usize));
    stage.write("The model takes 8,000 tokens.");
    send(&mut stage);
    engine.lose(&mut stage);
    assert_eq!(label(&mut stage, "write-foot"), "No answer from Gitea. Look for it above first.");
    assert!(is_there(&mut stage, "send-answer"), "the text is still in its box");
}
