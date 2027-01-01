//! What the tests of the screens share.
#![allow(dead_code, reason = "each test uses only a part of it")]

use protocol::{Command, replica::Replica};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{client::Ask as _, screens};

pub const ANSWER: Duration = Duration::from_millis(60);
/// The effects of the demo answer after 300 ms.
pub const EFFECT: Duration = Duration::from_millis(400);

pub fn open(name: &str) -> Stage {
    let screen = screens::all().into_iter().find(|screen| screen.name == name);
    let screen = screen.unwrap_or_else(|| panic!("no screen {name}"));
    let mut stage = screen.open(Look::default()).expect("the screen opens");
    stage.wait(ANSWER);
    stage
}

/// The window has its motion from here.
pub fn moves(stage: &mut Stage) {
    stage.update(|cx| {
        let look = ui::Design::global(cx).look;
        Look { still: false, ..look }.apply(cx);
    });
}

const FRAME: Duration = Duration::from_millis(10);

/// The window draws its motion during this time.
pub fn frames(stage: &mut Stage, time: Duration) {
    for _ in 0..time.as_millis() / FRAME.as_millis() {
        stage.wait(FRAME);
    }
}

pub fn command(stage: &mut Stage, command: Command) {
    stage.update(|cx| cx.command(command));
    stage.wait(ANSWER);
}

pub fn replica<R>(stage: &mut Stage, read: impl FnOnce(&Replica) -> R) -> R {
    stage.update(|cx| read(cx.replica()))
}

pub fn is_there(stage: &mut Stage, id: impl Into<ElementId>) -> bool {
    stage.find(id).is_some()
}

pub fn label(stage: &mut Stage, id: impl Into<ElementId>) -> String {
    let id = id.into();
    let found = stage.find(id.clone()).unwrap_or_else(|| panic!("{id} is not on the screen"));
    found.label().unwrap_or_default().to_string()
}

pub fn text(id: impl Into<SharedString>) -> ElementId {
    ElementId::Name(id.into())
}

pub fn clipboard(stage: &mut Stage) -> String {
    stage.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text()).unwrap_or_default()
}

/// The panel is on the screen and shows the code.
pub fn shows_code(stage: &mut Stage) -> bool {
    let mut subjects = (0..4usize).filter_map(|at| stage.find(("subject", at)));
    subjects.any(|subject| subject.selected() == Some(true) && subject.label() == Some("Code"))
}

pub fn dispatch(stage: &mut Stage, action: impl Action) {
    stage.in_window(|window, cx| window.dispatch_action(Box::new(action), cx));
    stage.wait(ANSWER);
}

/// The item of a menu, by its name.
pub fn item(stage: &mut Stage, menu: &str, name: &str) -> ElementId {
    let id = |index: u64| ElementId::NamedInteger(menu.to_string().into(), index);
    let found = (0..20).map(id).find(|id| stage.find(id.clone()).is_some_and(|item| item.label() == Some(name)));
    found.unwrap_or_else(|| panic!("{name} is not in {menu}"))
}

/// The button of the message at the bottom right.
pub fn act(stage: &mut Stage) -> Option<ElementId> {
    let mut ids = (0..4_usize).map(|id| ElementId::from(("told-act", id)));
    ids.find(|id| stage.find(id.clone()).is_some())
}
