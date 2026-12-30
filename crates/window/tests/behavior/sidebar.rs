//! The threads of the sidebar: what a thread at work does, and the older threads that fold.

use crate::common::*;
use demo::{Demo, Moment};
use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
use protocol::fixtures::thread;
use protocol::*;
use stage::Stage;
use ui::prelude::*;
use window::{
    Page, Shell,
    go::{Go, Target},
    screens,
};

/// The window on a page of this demo.
pub fn opened(demo: Demo, page: Page) -> Stage {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(demo, cx));
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    stage.wait(ANSWER);
    stage
}

fn shown(demo: Demo) -> Stage {
    opened(demo, Page::Thread("th_readme".into()))
}

fn in_support(id: &str, title: &str) -> Thread {
    Thread { workspace: "ws_support".into(), title: title.into(), named: true, ..thread(id) }
}

#[test]
fn a_thread_says_which_agents_work_after_its_turn() {
    let mut demo = Demo::new();
    let agents = vec!["Structure".to_string(), "Craft".to_string()];
    demo.put(Change::Thread(Thread { launched: 3, agents, ..in_support("th_team", "Redesign") }));
    let mut stage = shown(demo);
    assert_eq!(label(&mut stage, text("thread-th_team")), "Redesign, 2 agents, 1 command");
}

#[test]
fn the_older_threads_fold_until_the_user_opens_them() {
    let mut demo = Demo::new();
    for index in 0..12 {
        let old = Thread { updated_at: Timestamp(index), ..in_support(&format!("th_old{index}"), "Old work") };
        demo.put(Change::Thread(old));
    }
    let mut stage = shown(demo);
    assert!(!is_there(&mut stage, text("thread-th_old0")), "the oldest thread folds");
    assert!(label(&mut stage, "older").contains("older threads"));
    stage.reach("threads", "older");
    stage.click("older");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, text("thread-th_old0")));
    assert_eq!(label(&mut stage, "older"), "Hide the older ones");
}

fn title(stage: &mut Stage, thread: &'static str) -> String {
    replica(stage, |replica| replica.threads[&thread.into()].title.clone())
}

fn is_archived(stage: &mut Stage) -> bool {
    replica(stage, |replica| replica.threads[&"th_readme".into()].archived)
}

fn choose(stage: &mut Stage, name: &str) {
    stage.right_click(text("thread-th_readme"));
    let choice = item(stage, "row-menu", name);
    stage.click(choice);
    stage.wait(ANSWER);
}

/// The two events of the mouse, as the computer sends them. `Stage::click` draws the window before the click has all
/// its effects, so a menu that closes is not there any more for the message that it sends.
fn mouse(stage: &mut Stage, id: &ElementId) {
    let position = stage.find(id.clone()).expect("the element is on the screen").bounds().center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
    stage.in_window(|window, cx| window.dispatch_event(PlatformInput::MouseDown(down), cx));
    let up = MouseUpEvent { button, position, modifiers, click_count: 1 };
    stage.in_window(|window, cx| window.dispatch_event(PlatformInput::MouseUp(up), cx));
    stage.wait(ANSWER);
}

#[test]
fn an_archived_thread_comes_back_with_undo() {
    let mut stage = shown(Demo::new());
    stage.right_click(text("thread-th_readme"));
    let choice = item(&mut stage, "row-menu", "Archive");
    mouse(&mut stage, &choice);
    assert!(is_archived(&mut stage) && !is_there(&mut stage, text("thread-th_readme")));
    assert!(!is_there(&mut stage, "send"), "its page closes");
    let undo = act(&mut stage).expect("the message has a button");
    assert_eq!(label(&mut stage, undo.clone()), "Undo");
    stage.click(undo);
    stage.wait(ANSWER);
    assert!(!is_archived(&mut stage) && is_there(&mut stage, text("thread-th_readme")));
}

#[test]
fn an_archived_thread_can_be_found_read_and_brought_back() {
    let mut stage = opened(Demo::new(), Page::Work);
    command(&mut stage, Command::Archive { thread: "th_readme".into() });
    dispatch(&mut stage, window::go::Open(window::go::Overlay::Palette(window::go::PaletteMode::All)));
    stage.write("readme for");
    stage.wait(ANSWER);
    let row = label(&mut stage, ("result", 1usize));
    assert!(row.starts_with("README for the node") && row.contains("Archived"), "{row}");
    stage.press("enter");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "archived"), "the thread says that it is archived");
    command(&mut stage, Command::Pin { what: RowOf::Thread("th_spec".into()), on: true });
    assert!(is_there(&mut stage, "archived"), "a change elsewhere does not close the page");
    stage.click("restore");
    stage.wait(ANSWER);
    assert!(!is_archived(&mut stage) && !is_there(&mut stage, "archived"));
    assert!(is_there(&mut stage, "send"), "the page stays");

    command(&mut stage, Command::Archive { thread: "th_readme".into() });
    assert!(!is_there(&mut stage, "send"), "a thread that leaves closes its page");
}

#[test]
fn a_message_brings_an_archived_thread_back() {
    let mut stage = opened(Demo::new(), Page::Work);
    command(&mut stage, Command::Archive { thread: "th_readme".into() });
    dispatch(&mut stage, Go(Target::Thread("th_readme".into())));
    stage.write("Go on with the README");
    stage.press("enter");
    stage.wait(EFFECT);
    assert!(!is_archived(&mut stage));
    assert!(is_there(&mut stage, "stop"), "the page stays, and Claude works");
    assert!(is_there(&mut stage, text("thread-th_readme")));
}

#[test]
fn escape_leaves_the_title_of_a_thread_as_it_was() {
    let mut stage = shown(Demo::new());
    let before = title(&mut stage, "th_readme");
    choose(&mut stage, "Rename");
    stage.write("Something else");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "thread-title"));
    assert_eq!(title(&mut stage, "th_readme"), before);
    stage.write("a");
    assert_eq!(title(&mut stage, "th_readme"), before, "the keyboard is in the page again");
}

#[test]
fn a_new_title_takes_the_place_of_the_old_one() {
    let mut stage = shown(Demo::new());
    choose(&mut stage, "Rename");
    stage.write("Guide for the node");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_eq!(title(&mut stage, "th_readme"), "Guide for the node");
}

#[test]
fn a_pinned_ticket_says_what_it_waits_for() {
    let mut stage = opened(Demo::on_ticket(Moment::Plan), Page::Work);
    let row = label(&mut stage, text("side-ticket-ticket_STORE-214"));
    assert!(row.ends_with("Plan is ready to read"), "{row}");
    let mut stage = opened(Demo::on_ticket(Moment::Review), Page::Work);
    let row = label(&mut stage, text("side-ticket-ticket_STORE-214"));
    assert!(!row.contains("In Progress"), "{row}");
}
