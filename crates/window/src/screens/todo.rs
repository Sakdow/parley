//! The todos: the list, a new one with its day, an open one, the done ones and the empty list.

use super::{Page, Screen};
use demo::Demo;
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;

const PAUSE: Duration = Duration::from_millis(60);

pub fn all() -> Vec<Screen> {
    let screen = |name, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, || Page::Todo, Vec::new())
    };
    vec![
        screen("todo", Demo::new, |_| {}),
        screen("todo-written", Demo::new, |stage| stage.write("Order the new chairs on Monday")),
        screen("todo-calendar", Demo::new, |stage| stage.click("todo-when")),
        screen("todo-open", Demo::new, |stage| stage.click(id("todo-todo_talk"))),
        screen("todo-move", Demo::new, |stage| {
            stage.click(id("todo-todo_talk"));
            stage.wait(PAUSE);
            stage.click("todo-date");
        }),
        screen("todo-done", Demo::new, |stage| {
            stage.click(id("todo-todo_printer-tick"));
            stage.click("todo-done");
        }),
        screen("todo-empty", Demo::no_todos, |_| {}),
        screen("todo-many", Demo::many_todos, |_| {}),
    ]
}

fn id(text: &'static str) -> SharedString {
    text.into()
}
