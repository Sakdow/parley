//! The todos as a user meets them: the words that say a day, two actions in a row, an engine that refuses, long texts.

use crate::{
    common::*,
    engine::{Does, Engine},
    sidebar::opened,
};
use demo::Demo;
use protocol::{wire::ToEngine, *};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::Page;

const LEAVES: Duration = Duration::from_millis(2100);
const SAVE: Duration = Duration::from_millis(600);

fn page(demo: Demo) -> Stage {
    opened(demo, Page::Todo)
}

fn row(todo: &str) -> ElementId {
    text(format!("todo-todo_{todo}"))
}

fn part(todo: &str, part: &str) -> ElementId {
    text(format!("todo-todo_{todo}-{part}"))
}

fn known(stage: &mut Stage, todo: &str) -> Option<Todo> {
    let id = TodoId::from(format!("todo_{todo}").as_str());
    replica(stage, |replica| replica.todos.get(&id).cloned())
}

fn count(stage: &mut Stage) -> usize {
    replica(stage, |replica| replica.todos.len())
}

fn last(stage: &mut Stage) -> Todo {
    replica(stage, |replica| replica.todos.values().max_by_key(|todo| todo.order).cloned()).expect("a todo")
}

fn day(text: &str) -> Option<Day> {
    Some(text.parse().expect("a day"))
}

/// The todo that these words give on Thursday 17 December 2026.
fn added(words: &str) -> (String, Option<Day>) {
    let mut stage = page(Demo::new());
    stage.write(words);
    stage.press("enter");
    stage.wait(ANSWER);
    let todo = last(&mut stage);
    (todo.title, todo.day)
}

fn told(stage: &mut Stage) -> usize {
    (0..6_usize).filter(|id| stage.find(("told-act", *id)).is_some()).count()
}

#[test]
fn a_part_of_the_day_leaves_the_title_with_its_day_or_stays_with_it() {
    for (words, half) in [
        ("Call the bank tomorrow morning", "Call the bank morning"),
        ("Call the bank Monday afternoon", "Call the bank afternoon"),
        ("Appeler la banque demain matin", "Appeler la banque matin"),
        ("Appeler la banque lundi soir", "Appeler la banque soir"),
    ] {
        assert_ne!(added(words).0, half, "{words}");
    }
}

#[test]
fn a_weekday_with_its_number_is_that_date() {
    assert_eq!(added("Appeler la banque lundi 28").1, day("2026-12-28"));
}

#[test]
fn a_weekday_with_this_leaves_the_whole_words() {
    assert_eq!(added("Call the bank this Friday"), ("Call the bank".into(), day("2026-12-18")));
    assert_eq!(added("Appeler la banque ce lundi"), ("Appeler la banque".into(), day("2026-12-21")));
}

#[test]
fn the_verb_may_is_not_a_month() {
    assert_eq!(added("Look why step 2 may fail"), ("Look why step 2 may fail".into(), None));
}

#[test]
fn a_part_of_a_whole_is_not_a_date() {
    assert_eq!(added("Write the guide, part 1/2").0, "Write the guide, part 1/2");
}

#[test]
fn a_box_that_the_user_empties_understands_the_next_day() {
    let mut stage = page(Demo::new());
    stage.write("Read the Monday report");
    stage.click("todo-no-day");
    stage.press("ctrl-a");
    stage.press("backspace");
    stage.write("Call Ada tomorrow");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "todo-when"), "Tomorrow");
}

#[test]
fn two_todos_done_in_a_row_come_back_one_by_one() {
    let mut stage = page(Demo::new());
    stage.click(part("printer", "tick"));
    stage.wait(ANSWER);
    stage.click(part("room", "tick"));
    stage.wait(ANSWER);
    stage.wait(LEAVES);
    for _ in 0..2 {
        let undo = act(&mut stage).expect("a way back for each");
        stage.click(undo);
        stage.wait(ANSWER);
    }
    assert!(known(&mut stage, "printer").expect("it").is_open());
    assert!(known(&mut stage, "room").expect("it").is_open());
}

#[test]
fn two_deletes_in_a_row_come_back_one_by_one() {
    let mut stage = page(Demo::new());
    let before = count(&mut stage);
    stage.press("down");
    stage.press("delete");
    stage.wait(ANSWER);
    stage.press("delete");
    stage.wait(ANSWER);
    assert_eq!(count(&mut stage), before - 2);
    for _ in 0..2 {
        let undo = act(&mut stage).expect("a way back for each");
        stage.click(undo);
        stage.wait(ANSWER);
    }
    assert_eq!(count(&mut stage), before);
}

#[test]
fn a_message_that_says_done_leaves_when_the_user_opens_the_todo_again() {
    let mut stage = page(Demo::new());
    stage.click(part("printer", "tick"));
    stage.wait(ANSWER);
    stage.click(part("printer", "tick"));
    stage.wait(ANSWER);
    assert!(known(&mut stage, "printer").expect("it").is_open());
    assert_eq!(told(&mut stage), 0, "the todo is not done");
}

#[test]
fn a_done_that_the_engine_refuses_stays_open_and_no_message_says_done() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Todo);
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::Todo(_), .. } => Does::Refuses,
        _ => Does::Answers,
    });
    stage.click(part("printer", "tick"));
    stage.wait(LEAVES);
    assert!(is_there(&mut stage, row("printer")));
    assert_eq!(told(&mut stage), 0, "there is nothing to undo");
}

#[test]
fn a_delete_that_the_engine_refuses_keeps_the_row_and_no_message_says_deleted() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Todo);
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::Todo(_), .. } => Does::Refuses,
        _ => Does::Answers,
    });
    stage.click(row("printer"));
    stage.click("todo-delete");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, row("printer")));
    assert_eq!(told(&mut stage), 0, "there is nothing to undo");
}

#[test]
fn a_todo_changed_in_another_window_keeps_both_changes() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Todo);
    stage.click(row("printer"));
    let there = known(&mut stage, "printer").expect("it");
    engine.put(&mut stage, Change::Todo(Todo { text: "The blue ones".into(), ..there }));
    stage.write("!");
    stage.wait(SAVE);
    let todo = known(&mut stage, "printer").expect("it");
    assert_eq!((todo.title.as_str(), todo.text.as_str()), ("Call the printer about the posters!", "The blue ones"));
}

/// The user opens the calendar to look, then clicks at the same place to close it.
#[test]
fn a_second_click_at_the_same_place_takes_no_day() {
    let mut stage = page(Demo::new());
    let center = |stage: &mut Stage, id: &'static str| stage.find(id).expect(id).bounds().center();
    let new = center(&mut stage, "todo-when");
    stage.click("todo-when");
    stage.wait(ANSWER);
    let today = stage.find(("todo-quick", 0usize)).expect("Today").bounds();
    let takes = today.contains(&new);
    stage.press("escape");
    stage.click(row("talk"));
    stage.wait(ANSWER);
    let old = center(&mut stage, "todo-date");
    stage.click("todo-date");
    stage.wait(ANSWER);
    stage.wait(ANSWER);
    let today = stage.find(("todo-quick", 0usize)).expect("Today").bounds();
    assert_eq!(
        (takes, today.contains(&old)),
        (false, false),
        "Today opens under the mouse, for the new todo and the open one"
    );
}
