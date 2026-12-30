//! The palette: what the user types finds the thread, the file or the action, and Enter opens it.

use crate::common::*;
use jiff::tz::TimeZone;
use protocol::{FoundFile, Query, Reply, RequestId, wire::FromEngine, wire::ToEngine};
use stage::Stage;
use std::{cell::RefCell, rc::Rc};
use ui::prelude::ElementId;
use window::{
    client::{Client, Incoming, Link},
    go::{Open, Overlay, PaletteMode},
};

const FIRST: (&str, usize) = ("result", 0);

fn write(stage: &mut Stage, text: &str) {
    stage.write(text);
    stage.wait(ANSWER);
}

/// The rows on the screen. The titles between them have no id.
fn rows(stage: &mut Stage) -> Vec<String> {
    (0..20usize).filter_map(|at| stage.find(("result", at))?.label().map(str::to_string)).collect()
}

fn selected(stage: &mut Stage) -> String {
    let at = (0..20usize).find(|at| stage.find(("result", *at)).is_some_and(|row| row.selected() == Some(true)));
    label(stage, ("result", at.expect("a selected row")))
}

#[test]
fn a_name_then_enter_opens_the_file() {
    let mut stage = open("thread");
    assert!(!shows_code(&mut stage));
    stage.press("ctrl-p");
    stage.wait(ANSWER);
    write(&mut stage, "operations.ts");
    assert!(selected(&mut stage).starts_with("operations.ts"), "{:?}", rows(&mut stage));
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, FIRST), "the palette closes");
    assert!(shows_code(&mut stage), "the file shows in the panel");
}

#[test]
fn the_arrows_choose_and_escape_changes_nothing() {
    let mut stage = open("palette");
    let before = selected(&mut stage);
    stage.press("down");
    assert_ne!(selected(&mut stage), before);
    stage.press("up");
    assert_eq!(selected(&mut stage), before);
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("result", 1usize)));
    stage.write("a");
    assert!(!is_there(&mut stage, ("result", 1usize)), "the keyboard is in the page again");
}

#[test]
fn a_page_comes_before_the_settings_with_the_same_name() {
    for name in ["tickets", "agents", "work", "code"] {
        let mut stage = open("palette");
        write(&mut stage, name);
        assert!(selected(&mut stage).to_lowercase().starts_with(name), "{name}: {}", selected(&mut stage));
    }
}

#[test]
fn the_search_in_the_files_is_there_when_nothing_has_the_name() {
    let mut stage = open("palette-nothing");
    stage.click("search-files");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "search-files") && is_there(&mut stage, "palette"));
    assert!(is_there(&mut stage, "case"), "the options of the search in the files show");
}

#[test]
fn a_thread_opens_by_its_title() {
    let mut stage = open("palette");
    write(&mut stage, "readme");
    assert!(selected(&mut stage).starts_with("README for the node"));
    stage.press("enter");
    stage.wait(ANSWER);
    let seen = replica(&mut stage, |replica| replica.open.contains_key(&"th_readme".into()));
    assert!(seen, "the window asked for the thread");
}

#[test]
fn a_text_in_the_files_has_its_line_and_its_options() {
    let mut stage = open("palette-text");
    let all = rows(&mut stage);
    assert!(all.len() > 3 && all.iter().all(|row| row.starts_with("Line ")), "{all:?}");
    stage.click("case");
    stage.press("ctrl-a");
    write(&mut stage, "CLIENT");
    assert_eq!(rows(&mut stage), Vec::<String>::new(), "no line has the word in capitals");
    stage.click("case");
    stage.wait(ANSWER);
    assert!(!rows(&mut stage).is_empty());
}

/// An engine that answers only when the test says so.
struct Slow {
    asked: Rc<RefCell<Vec<(RequestId, String)>>>,
    answers: async_channel::Sender<Incoming>,
}

impl Slow {
    fn install(stage: &mut Stage) -> Self {
        let (answers, input) = async_channel::unbounded();
        let asked = Rc::new(RefCell::new(Vec::new()));
        let kept = asked.clone();
        let out = move |frame| {
            if let ToEngine::Query { id, query: Query::FindFile { text, .. } } = frame {
                kept.borrow_mut().push((id, text));
            }
        };
        stage.update(|cx| {
            Client::install(
                Link { out: Box::new(out), input, claim: Box::new(|| {}) },
                Some(demo::NOW),
                TimeZone::UTC,
                cx,
            )
        });
        answers.try_send(Incoming::Connected).expect("the window listens");
        stage.settle();
        Self { asked, answers }
    }

    fn answer(&self, stage: &mut Stage, text: &str, path: &str) {
        let at = self.asked.borrow().iter().position(|(_, asked)| asked == text).expect("the palette asked for it");
        let (id, _) = self.asked.borrow_mut().remove(at);
        let file = FoundFile { repo: "repo_nodes".into(), path: path.into(), hits: Vec::new() };
        let reply = FromEngine::Reply { id, result: Ok(Reply::Files(vec![file])) };
        self.answers.try_send(Incoming::Frame(Box::new(reply))).expect("the window listens");
        stage.wait(ANSWER);
    }
}

#[test]
fn a_search_that_finds_nothing_becomes_a_question() {
    for screen in ["palette-nothing", "palette-none"] {
        let mut stage = open(screen);
        stage.wait(ANSWER);
        assert!(is_there(&mut stage, "ask-claude"), "{screen}");
        stage.press("enter");
        stage.wait(ANSWER);
        assert!(!is_there(&mut stage, "palette") && is_there(&mut stage, "ask"), "{screen}");
    }
}

#[test]
fn a_slow_answer_does_not_replace_a_new_one() {
    let mut stage = open("thread");
    let engine = Slow::install(&mut stage);
    dispatch(&mut stage, Open(Overlay::Palette(PaletteMode::Files)));
    write(&mut stage, "p");
    write(&mut stage, "a");
    engine.answer(&mut stage, "pa", "new/page.ts");
    assert!(label(&mut stage, ElementId::from(FIRST)).starts_with("page.ts"));
    engine.answer(&mut stage, "p", "old/parts.ts");
    let rows = rows(&mut stage);
    assert_eq!(rows.len(), 1);
    assert!(rows[0].starts_with("page.ts"), "{rows:?}");
}
