//! The page of the todos: the user writes one with its day, changes it, ticks it and gives it to Claude.

use crate::{
    common::*,
    engine::{Does, Engine},
    sidebar::opened,
};
use demo::Demo;
use protocol::{Change, Command, Day, Live, Todo, TodoCommand, TodoId, wire::ToEngine};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{Page, go::OpenTodo};

/// Longer than the time that a done todo stays at its place.
const LEAVES: Duration = Duration::from_millis(2100);
/// Longer than the time between two saves of an open todo.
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

/// The todo that the user wrote last.
fn last(stage: &mut Stage) -> Todo {
    replica(stage, |replica| replica.todos.values().max_by_key(|todo| todo.order).cloned()).expect("a todo")
}

fn day(text: &str) -> Option<Day> {
    Some(text.parse().expect("a day"))
}

#[test]
fn the_page_opens_from_the_sidebar_and_from_its_key_and_the_way_back_leaves_it() {
    let mut stage = opened(Demo::new(), Page::Work);
    stage.click("nav-todo");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "todo-box"));
    assert_eq!(stage.find("nav-todo").and_then(|row| row.selected()), Some(true));
    stage.press("alt-left");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "todo-box"));
    dispatch(&mut stage, OpenTodo);
    assert!(is_there(&mut stage, "todo-box"));
}

#[test]
fn a_new_todo_takes_its_day_from_its_words() {
    let mut stage = page(Demo::new());
    stage.write("Order the chairs on Monday");
    assert_eq!(label(&mut stage, "todo-when"), "Monday");
    stage.press("enter");
    stage.wait(ANSWER);
    let todo = last(&mut stage);
    assert_eq!((todo.title.as_str(), todo.day), ("Order the chairs", day("2026-12-21")));
    assert_eq!(label(&mut stage, "todo-when"), "No date", "the box is ready for the next one");
    let before = count(&mut stage);
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(count(&mut stage), before, "an empty box adds nothing");
    stage.write("Water the plant");
    stage.click("todo-add");
    stage.wait(ANSWER);
    assert_eq!((last(&mut stage).title.as_str(), last(&mut stage).day), ("Water the plant", None));
}

#[test]
fn a_day_taken_by_hand_wins_over_the_words() {
    let mut stage = page(Demo::new());
    stage.write("Read the Monday report tomorrow");
    stage.click("todo-no-day");
    assert_eq!(label(&mut stage, "todo-when"), "No date");
    stage.click("todo-when");
    stage.click(("todo-quick", 0usize));
    assert!(!is_there(&mut stage, "todo-calendar"), "a day closes the calendar");
    stage.press("enter");
    stage.wait(ANSWER);
    let todo = last(&mut stage);
    assert_eq!((todo.title.as_str(), todo.day), ("Read the Monday report tomorrow", day("2026-12-17")));
}

#[test]
fn the_arrows_take_a_day_in_the_calendar_and_escape_closes_it() {
    let mut stage = page(Demo::new());
    stage.write("Call");
    stage.click("todo-when");
    for key in ["down", "right", "enter"] {
        stage.press(key);
    }
    assert_eq!(label(&mut stage, "todo-when"), "25 December");
    stage.click("todo-when");
    stage.press("escape");
    assert!(!is_there(&mut stage, "todo-calendar"));
    stage.write(" Ada");
    stage.press("enter");
    stage.wait(ANSWER);
    let todo = last(&mut stage);
    assert_eq!((todo.title.as_str(), todo.day), ("Call Ada", day("2026-12-25")), "the keyboard is back in the box");
}

#[test]
fn the_arrows_take_a_past_day_of_this_month_and_stop_at_the_first_one() {
    let mut stage = page(Demo::new());
    stage.write("Call");
    stage.click("todo-when");
    for key in ["left", "left", "enter"] {
        stage.press(key);
    }
    assert_eq!(label(&mut stage, "todo-when"), "2 days late");
    stage.click("todo-when");
    for key in ["up", "up", "up", "up", "up", "enter"] {
        stage.press(key);
    }
    assert_eq!(label(&mut stage, "todo-when"), "17 days late", "the first day that the month shows");
}

#[test]
fn the_months_before_today_are_closed() {
    let mut stage = page(Demo::new());
    stage.click("todo-when");
    let first = label(&mut stage, ("todo-day", 0usize));
    stage.click("todo-month-before");
    assert_eq!(label(&mut stage, ("todo-day", 0usize)), first);
    stage.click("todo-month-after");
    assert_eq!(label(&mut stage, ("todo-day", 4usize)), "Friday 1 January 2027");
}

#[test]
fn an_open_todo_saves_its_words_and_its_day() {
    let mut stage = page(Demo::new());
    stage.click(row("printer"));
    stage.write(", again");
    stage.wait(SAVE);
    assert_eq!(known(&mut stage, "printer").expect("it").title, "Call the printer about the posters, again");
    stage.click("todo-date");
    stage.click(("todo-quick", 1usize));
    stage.wait(ANSWER);
    assert_eq!(known(&mut stage, "printer").expect("it").day, day("2026-12-18"));
    assert!(is_there(&mut stage, "todo-title"), "it stays open in its new group");
    stage.write("!");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "todo-title"));
    assert_eq!(known(&mut stage, "printer").expect("it").title, "Call the printer about the posters, again!");
}

#[test]
fn an_open_title_shows_all_its_words_and_gives_its_next_lines_to_the_description() {
    let mut stage = page(Demo::new());
    stage.click(row("printer"));
    let tall = |stage: &mut Stage| stage.find("todo-title").expect("the title").bounds().size.height;
    let one_line = tall(&mut stage);
    stage.write(&", and one more word".repeat(12));
    assert!(tall(&mut stage) > one_line * 1.5, "a long title wraps");
    stage.press("ctrl-a");
    stage.write("Call the printer");
    stage.press("shift-enter");
    stage.write("Ask for the blue ones");
    stage.press("escape");
    stage.wait(ANSWER);
    let todo = known(&mut stage, "printer").expect("it");
    assert_eq!(todo.title, "Call the printer");
    assert!(todo.text.starts_with("Ask for the blue ones"), "{}", todo.text);
}

#[test]
fn another_page_saves_the_open_todo() {
    let mut stage = page(Demo::new());
    stage.click(row("printer"));
    stage.write("!");
    stage.click("nav-work");
    stage.wait(ANSWER);
    assert_eq!(known(&mut stage, "printer").expect("it").title, "Call the printer about the posters!");
    stage.press("alt-left");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "todo-title"), "the page comes back without an open todo");
}

#[test]
fn a_done_todo_leaves_after_a_moment_and_comes_back() {
    let mut stage = page(Demo::new());
    stage.click(part("printer", "tick"));
    stage.wait(ANSWER);
    assert!(!known(&mut stage, "printer").expect("it").is_open());
    assert!(is_there(&mut stage, row("printer")), "it stays while its box fills");
    stage.wait(LEAVES);
    assert!(!is_there(&mut stage, row("printer")));
    let undo = act(&mut stage).expect("a way back");
    stage.click(undo);
    stage.wait(ANSWER);
    assert!(known(&mut stage, "printer").expect("it").is_open());
    assert!(is_there(&mut stage, row("printer")));
}

#[test]
fn a_second_click_during_the_leave_opens_the_todo_again() {
    let mut stage = page(Demo::new());
    stage.click(part("printer", "tick"));
    stage.wait(ANSWER);
    stage.click(part("printer", "tick"));
    stage.wait(LEAVES);
    assert!(known(&mut stage, "printer").expect("it").is_open());
    assert!(is_there(&mut stage, row("printer")));
}

#[test]
fn the_done_todos_show_on_demand_and_leave_together() {
    let mut stage = page(Demo::new());
    assert!(!is_there(&mut stage, row("lamp")));
    stage.click("todo-done");
    assert!(is_there(&mut stage, row("lamp")));
    let before = count(&mut stage);
    stage.click("todo-clear");
    stage.wait(ANSWER);
    assert_eq!(count(&mut stage), before - 2);
    assert!(!is_there(&mut stage, "todo-done"));
    let undo = act(&mut stage).expect("a way back");
    stage.click(undo);
    stage.wait(ANSWER);
    assert_eq!(count(&mut stage), before);
}

#[test]
fn the_keys_go_from_the_box_to_the_list_and_back() {
    let mut stage = page(Demo::new());
    stage.press("down");
    assert_eq!(stage.find(row("chairs")).and_then(|row| row.selected()), Some(true));
    stage.press("down");
    stage.press("down");
    stage.press("enter");
    stage.write("!");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(known(&mut stage, "printer").expect("it").title, "Call the printer about the posters!");
    stage.press("space");
    stage.wait(LEAVES);
    assert!(!known(&mut stage, "printer").expect("it").is_open());
    assert_eq!(stage.find(row("room")).and_then(|row| row.selected()), Some(true), "the next one takes its place");
    stage.press("delete");
    stage.wait(ANSWER);
    assert!(known(&mut stage, "room").is_none());
    for _ in 0..3 {
        stage.press("up");
    }
    stage.write("Written in the box");
    assert_eq!(label(&mut stage, "todo-when"), "No date");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(last(&mut stage).title, "Written in the box");
}

#[test]
fn a_deleted_todo_comes_back_with_its_last_words() {
    let mut stage = page(Demo::new());
    stage.click(row("printer"));
    stage.write("!");
    stage.click("todo-delete");
    stage.wait(ANSWER);
    assert!(known(&mut stage, "printer").is_none());
    let undo = act(&mut stage).expect("a way back");
    stage.click(undo);
    stage.wait(ANSWER);
    assert_eq!(known(&mut stage, "printer").expect("it").title, "Call the printer about the posters!");
}

#[test]
fn a_todo_without_words_leaves_when_it_closes() {
    let mut stage = page(Demo::new());
    stage.click(row("printer"));
    stage.press("ctrl-a");
    stage.press("backspace");
    stage.wait(SAVE);
    assert!(known(&mut stage, "printer").is_some(), "nothing leaves while the user writes");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(known(&mut stage, "printer").is_none());
    let undo = act(&mut stage).expect("a way back");
    stage.click(undo);
    stage.wait(ANSWER);
    assert_eq!(known(&mut stage, "printer").expect("it").title, "Call the printer about the posters");
}

#[test]
fn claude_gets_the_todo_in_a_thread_and_the_row_leads_to_it() {
    let mut stage = page(Demo::new());
    stage.click(row("printer"));
    stage.click("todo-ask");
    stage.wait(ANSWER);
    let thread = known(&mut stage, "printer").expect("it").thread.expect("a thread");
    assert!(is_there(&mut stage, "message"), "the conversation opens");
    stage.press("alt-left");
    stage.wait(ANSWER);
    stage.click(part("printer", "thread"));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "message"));
    assert!(replica(&mut stage, |replica| replica.threads.contains_key(&thread)));
}

#[test]
fn a_refused_todo_gives_the_words_back() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Todo);
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::Todo(_), .. } => Does::Refuses,
        _ => Does::Answers,
    });
    let before = count(&mut stage);
    stage.write("Call Ada on Monday");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!((count(&mut stage), label(&mut stage, "todo-when")), (before, "Monday".into()));
    engine.on.set(|_| Does::Answers);
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(last(&mut stage).title, "Call Ada");
}

#[test]
fn a_todo_that_leaves_from_another_window_closes_here() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Todo);
    stage.click(row("printer"));
    stage.write("!");
    engine.put(&mut stage, Change::TodoGone("todo_printer".into()));
    assert!(!is_there(&mut stage, "todo-title"));
    stage.wait(SAVE);
    let is_change = |command: &Command| matches!(command, Command::Todo(TodoCommand::Change { .. }));
    assert!(!engine.heard.borrow().iter().any(is_change), "the words of a todo that is gone go nowhere");
}

#[test]
fn a_click_on_the_reminder_shows_the_page() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Work);
    engine.live(&mut stage, Live::ShowTodos);
    assert!(is_there(&mut stage, "todo-box"));
}

#[test]
fn a_todo_that_lands_out_of_view_is_told_and_the_box_stays() {
    let mut stage = page(Demo::many_todos());
    stage.write("The last one");
    stage.press("enter");
    for _ in 0..3 {
        stage.wait(ANSWER);
    }
    assert!(is_there(&mut stage, "todo-box"));
    let show = act(&mut stage).expect("a way to the todo");
    stage.click(show);
    stage.wait(ANSWER);
    let id = last(&mut stage).id;
    let shows = |stage: &mut Stage| stage.find(text(format!("todo-{id}"))).is_some_and(|row| row.visible());
    assert!(shows(&mut stage));
    stage.click("nav-work");
    stage.press("alt-left");
    stage.wait(ANSWER);
    assert!(shows(&mut stage), "the way back keeps the place of the list");
    stage.press("ctrl-d");
    stage.wait(ANSWER);
    stage.write("Written in the box");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(last(&mut stage).title, "Written in the box", "the key goes to the box");
}

#[test]
fn a_todo_that_opens_at_the_bottom_shows_all_its_card() {
    let mut stage = page(Demo::many_todos());
    let rows = (0..200).map(|at| row(&format!("many_{at}")));
    let places = rows.filter_map(|row| Some((stage.find(row.clone())?.bounds().center().y, row)));
    let on_page = places.filter(|(middle, _)| *middle < px(stage::SIZE.1)).collect::<Vec<_>>();
    let (_, lowest) = on_page.into_iter().max_by(|a, b| a.0.cmp(&b.0)).expect("a row");
    stage.click(lowest);
    stage.wait(ANSWER);
    stage.wait(ANSWER);
    let bottom = |stage: &mut Stage, id: &'static str| stage.find(id).expect(id).bounds().bottom();
    assert!(bottom(&mut stage, "todo-close") < px(stage::SIZE.1));
    stage.click("todo-date");
    stage.wait(ANSWER);
    stage.wait(ANSWER);
    assert!(bottom(&mut stage, "todo-close") < px(stage::SIZE.1), "the calendar moves the page too");
}

#[test]
fn an_empty_list_has_nothing_to_do_until_the_first_todo() {
    let mut stage = page(Demo::no_todos());
    assert!(is_there(&mut stage, "todo-owl"));
    stage.write("Call Ada");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "todo-owl"));
}

#[test]
fn the_palette_finds_a_todo_and_opens_it() {
    let mut stage = opened(Demo::new(), Page::Work);
    stage.press("ctrl-k");
    stage.wait(ANSWER);
    stage.write("posters");
    stage.wait(ANSWER);
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "todo-title"));
}
