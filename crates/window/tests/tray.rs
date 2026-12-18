//! « Ce que Claude sait »: find a skill, stop a server, read a rule.

mod common;

use common::*;
use protocol::Attachment;
use stage::Stage;

fn muted(stage: &mut Stage) -> Vec<String> {
    replica(stage, |replica| replica.threads[&"th_bug".into()].muted.clone())
}

/// The server whose name starts the label.
fn server(stage: &mut Stage, name: &str) -> usize {
    (0..12usize)
        .find(|at| stage.find(("server", *at)).and_then(|row| row.label().map(|l| l.starts_with(name))) == Some(true))
        .unwrap_or_else(|| panic!("no server {name}"))
}

#[test]
fn a_server_stops_for_this_thread_only() {
    let mut stage = open("tray");
    let before = muted(&mut stage);
    stage.write("logs");
    stage.wait(ANSWER);
    let logs = server(&mut stage, "logs");
    stage.click(("server", logs));
    stage.wait(ANSWER);
    let after = muted(&mut stage);
    assert!(after.contains(&"logs".to_string()) && !before.contains(&"logs".to_string()), "{after:?}");
    let other = replica(&mut stage, |replica| replica.threads[&"th_readme".into()].muted.clone());
    assert!(!other.contains(&"logs".to_string()));

    let logs = server(&mut stage, "logs");
    stage.click(("server", logs));
    stage.wait(ANSWER);
    assert_eq!(muted(&mut stage), before, "a second click starts it again");
}

#[test]
fn a_skill_goes_in_the_message() {
    let mut stage = open("tray");
    stage.write("writ");
    stage.wait(ANSWER);
    let first = label(&mut stage, ("skill", 1usize));
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("skill", 1usize)), "the tray closes");
    stage.press("enter");
    stage.wait(ANSWER);
    let sent = replica(&mut stage, |replica| replica.open[&"th_bug".into()].last_turn().unwrap().attachments.clone());
    let name = first.split(',').next().unwrap().to_string();
    assert_eq!(sent, [Attachment::Skill { name }], "the message has the keyboard and the skill");
}

#[test]
fn a_broken_server_gives_the_command_that_repairs_it() {
    let mut stage = open("tray");
    let broken = (0..12usize)
        .find(|at| {
            stage.find(("broken", *at)).is_some_and(|row| row.label().is_some_and(|l| l.contains("démarre pas")))
        })
        .expect("a server that does not start");
    stage.click(("fix", broken));
    let command = clipboard(&mut stage);
    assert!(command.starts_with("claude "), "{command}");
}

#[test]
fn a_filter_without_result_keeps_the_tray() {
    let mut stage = open("tray-none");
    assert!(!is_there(&mut stage, ("skill", 1usize)) && !is_there(&mut stage, ("server", 0usize)));
    stage.press("ctrl-a");
    stage.press("backspace");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("skill", 1usize)) && is_there(&mut stage, ("server", 0usize)));
}
