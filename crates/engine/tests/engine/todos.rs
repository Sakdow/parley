//! The todos of the user: they stay after a stop, Claude gets one, and the engine reminds of the day one time.

use crate::app::{App, Window};
use fake_claude::{Scenario, Turn as Plays};
use protocol::*;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

/// The seconds before UTC of a place where the time is now between `hour` and the next hour.
fn zone_at(hour: i64) -> i64 {
    let now = Timestamp::now().0 / 1000;
    let ahead = (hour * HOUR - now.rem_euclid(DAY) / HOUR * HOUR).rem_euclid(DAY);
    if ahead > 12 * HOUR { ahead - DAY } else { ahead }
}

/// The place in the form of the variable `TZ`, where the sign is the one of the way back to UTC.
fn tz(ahead: i64) -> String {
    format!("HERE{:+}", -ahead / HOUR)
}

fn today(ahead: i64) -> Day {
    Day::at(Timestamp::now(), ahead as i32)
}

fn add(window: &mut Window, id: &str, title: &str, day: Option<Day>) {
    let new = NewTodo { id: id.into(), title: title.into(), text: String::new(), day };
    window.command(Command::Todo(TodoCommand::Add(new))).unwrap();
}

fn todo(window: &mut Window, id: &str, is_it: impl Fn(&Todo) -> bool) -> Todo {
    window.until("the todo", |window| window.replica.todos.get(&id.into()).filter(|todo| is_it(todo)).cloned())
}

#[test]
fn a_todo_stays_after_a_stop_and_an_undo_gives_it_back() {
    let mut app = App::new(Scenario::new());
    let mut window = app.window();
    add(&mut window, "one", "Call Ada", Day::new(2027, 1, 12));
    window.command(Command::Todo(TodoCommand::Done { todo: "one".into(), done: true })).unwrap();
    let done = todo(&mut window, "one", |todo| !todo.is_open());
    app.kill();
    app.start();
    let mut window = app.window();
    assert_eq!(window.replica.todos.values().cloned().collect::<Vec<_>>(), std::slice::from_ref(&done));
    window.command(Command::Todo(TodoCommand::Done { todo: "one".into(), done: false })).unwrap();
    let open = todo(&mut window, "one", Todo::is_open);
    window.command(Command::Todo(TodoCommand::Delete { todos: vec!["one".into()] })).unwrap();
    window.until("the end of the todo", |window| window.replica.todos.is_empty().then_some(()));
    window.command(Command::Todo(TodoCommand::Restore { todos: vec![open.clone()] })).unwrap();
    assert_eq!(todo(&mut window, "one", |_| true), open);
}

#[test]
fn claude_gets_the_words_of_a_todo_in_a_new_thread() {
    let app = App::new(Scenario::new().turn(Plays::new().stream("Done.", 1, 1)));
    let folder = app.repo("nodes", &[("a.md", "one\n")]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let subjects = vec![Subject::Repo { repo: window.repo("nodes") }];
    add(&mut window, "one", "Correct the first line", None);
    let (id, turn) = (ThreadId::new(), TurnId::new());
    let thread = NewThread { id: id.clone(), workspace, subjects, mode: Mode::Auto, model: None, effort: None };
    window.command(Command::Todo(TodoCommand::Ask { todo: "one".into(), thread, turn: turn.clone() })).unwrap();
    window.show(&id);
    assert_eq!(window.end(&id, &turn).state, TurnState::Done);
    assert!(app.asked().iter().any(|text| text.contains("Correct the first line")));
    assert_eq!(todo(&mut window, "one", |todo| todo.thread.is_some()).thread, Some(id));
}

#[test]
fn the_todos_of_the_day_are_told_one_time_after_nine() {
    let mut app = App::new(Scenario::new());
    let (early, late) = (zone_at(3), zone_at(12));
    let mut window = app.window();
    // The user chose the days two days ago.
    let before = Timestamp(Timestamp::now().0 - 2 * DAY * 1000);
    let old = |id: &str, day: Day| Todo {
        title: "Call Ada".into(),
        day: Some(day),
        day_set_at: before,
        created_at: before,
        ..fixtures::todo(id)
    };
    let todos = vec![old("early", today(early)), old("late", today(late))];
    window.command(Command::Todo(TodoCommand::Restore { todos })).unwrap();
    app.kill();

    app.start_with(&[("TZ", &tz(early))]);
    assert_eq!(todo(&mut app.window(), "early", |_| true).told, None, "it is 3:00 where the user is");
    app.kill();

    app.start_with(&[("TZ", &tz(late))]);
    let told = todo(&mut app.window(), "late", |todo| todo.told.is_some());
    assert_eq!(told.told, Some(today(late)), "it is 12:00 where the user is");
}
