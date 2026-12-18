//! The terminal: what the user writes, what the program gets, and what stays when a view closes.

mod common;

use common::*;
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::client::Ask as _;

const PAUSE: Duration = Duration::from_millis(60);

fn enter(stage: &mut Stage, command: &str) {
    stage.write(command);
    stage.press("enter");
    stage.wait(PAUSE);
}

/// The rows of each terminal, the last one first.
fn texts(stage: &mut Stage) -> Vec<String> {
    stage.update(|cx| cx.live().terminals.values().map(|screen| screen.text()).collect())
}

fn shows(stage: &mut Stage, text: &str) -> bool {
    texts(stage).iter().any(|screen| screen.contains(text))
}

fn paste(stage: &mut Stage, text: &str) {
    stage.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.into())));
    stage.press("ctrl-shift-v");
    stage.wait(PAUSE);
}

#[test]
fn a_command_runs_and_its_output_shows() {
    let mut stage = open("shell");
    enter(&mut stage, "echo bonjour é 漢字");
    assert!(shows(&mut stage, "\nbonjour é 漢字"));
    stage.write("ecoh");
    for _ in 0..3 {
        stage.press("backspace");
    }
    enter(&mut stage, "cho un mot");
    assert!(shows(&mut stage, "\nun mot"));
}

#[test]
fn ctrl_c_stops_a_program_that_never_ends() {
    let mut stage = open("shell");
    enter(&mut stage, "yes");
    stage.wait(Duration::from_millis(500));
    let before = texts(&mut stage);
    stage.wait(Duration::from_millis(500));
    assert_ne!(texts(&mut stage), before, "the output goes on");
    stage.press("ctrl-c");
    stage.wait(PAUSE);
    let before = texts(&mut stage);
    stage.wait(Duration::from_millis(500));
    assert_eq!(texts(&mut stage), before);
}

#[test]
fn a_program_in_full_screen_gets_the_arrows() {
    let mut stage = open("shell-menu");
    let before = texts(&mut stage);
    assert!(before[0].contains("Branches"));
    stage.press("q");
    stage.wait(PAUSE);
    assert!(!shows(&mut stage, "Branches"), "the shell is back");
    assert!(shows(&mut stage, "$ menu"));
}

#[test]
fn a_pasted_text_waits_for_the_user() {
    let mut stage = open("shell");
    paste(&mut stage, "echo collé");
    assert!(shows(&mut stage, "$ echo collé"));
    assert!(!shows(&mut stage, "\ncollé"), "nothing runs before Enter");
    stage.press("enter");
    stage.wait(PAUSE);
    assert!(shows(&mut stage, "\ncollé"));
}

#[test]
fn a_closed_shell_starts_again_with_enter() {
    let mut stage = open("shell");
    assert!(!is_there(&mut stage, "relaunch"));
    enter(&mut stage, "exit 2");
    assert!(is_there(&mut stage, "relaunch"));
    stage.press("enter");
    stage.wait(PAUSE);
    assert!(!is_there(&mut stage, "relaunch"));
    enter(&mut stage, "echo encore");
    assert!(shows(&mut stage, "\nencore"));
}

#[test]
fn each_terminal_keeps_its_screen() {
    let mut stage = open("shell");
    enter(&mut stage, "echo premier");
    stage.click("new-terminal");
    stage.wait(PAUSE);
    enter(&mut stage, "echo second");
    assert_eq!(texts(&mut stage).len(), 2);
    assert!(stage.find(("shell", 1usize)).unwrap().selected().unwrap());

    stage.click(("shell", 0usize));
    enter(&mut stage, "echo fin");
    let screens = texts(&mut stage);
    let first = screens.iter().find(|screen| screen.contains("\npremier")).unwrap();
    assert!(first.contains("\nfin") && !first.contains("second"));
}

#[test]
fn the_drawer_and_the_tab_share_the_terminals() {
    let mut stage = open("drawer-shell");
    enter(&mut stage, "echo partage");
    stage.click("add-subject");
    stage.click(ElementId::NamedInteger("add".into(), 2));
    stage.wait(PAUSE);
    assert_eq!(texts(&mut stage).len(), 1, "the tab shows the shell of the drawer");
    assert!(is_there(&mut stage, "terminal-screen"));
    assert!(shows(&mut stage, "\npartage"));
}
