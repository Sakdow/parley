//! "Setup": what the app needs, what the user puts off, and the toast at start.

use crate::{
    common::*,
    engine::{Does, Engine},
};
use demo::Demo;
use protocol::{Command, Need, SetupState, wire::ToEngine};
use stage::Stage;
use window::Page;

fn state(stage: &mut Stage, need: Need) -> SetupState {
    replica(stage, |replica| replica.setup.iter().find(|item| item.need == need).map(|item| item.state.clone()))
        .unwrap_or(SetupState::Missing)
}

fn place(stage: &mut Stage, key: &str) -> usize {
    replica(stage, |replica| replica.setup.iter().position(|item| item.need.key() == key)).unwrap_or_default()
}

#[test]
fn a_need_put_off_stays_on_the_page_without_the_count() {
    let mut stage = open("setup");
    assert_eq!(label(&mut stage, "setup-status"), "4 parts are missing. The rest is ready.");
    assert_eq!(label(&mut stage, "setup-count"), "4", "the list of the pages says it too");
    let forge = place(&mut stage, "forge");
    stage.click(("setup-later", forge));
    stage.wait(ANSWER);
    assert!(replica(&mut stage, |replica| replica.settings.setup_later.contains(&"forge".to_string())));
    assert_eq!(label(&mut stage, "setup-status"), "3 parts are missing. One part waits for later.");
    assert_eq!(label(&mut stage, "setup-count"), "3");
    assert!(is_there(&mut stage, "setup-forge"), "the line keeps its button");
    assert!(!is_there(&mut stage, ("setup-later", forge)));
}

#[test]
fn the_name_for_the_commits_goes_to_git() {
    let mut stage = open("setup");
    stage.click("identity-name");
    stage.write("Ada Lovelace");
    stage.click("identity-email");
    stage.write("ada forge.test");
    stage.click("identity-save");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "identity-refused"), "an email without @ is refused");
    assert_eq!(state(&mut stage, Need::Identity), SetupState::Missing);

    stage.click("identity-email");
    stage.press("ctrl-a");
    stage.write("ada@forge.test");
    stage.click("identity-save");
    stage.wait(ANSWER);
    assert_eq!(state(&mut stage, Need::Identity), SetupState::Ready { found: "Ada Lovelace <ada@forge.test>".into() });
    assert!(!is_there(&mut stage, "identity-save"), "the form goes once Git knows the name");
}

#[test]
fn the_app_installs_the_program_of_a_language() {
    let mut stage = open("setup");
    let typescript = place(&mut stage, "language.typescript");
    stage.click(("setup-install", typescript));
    stage.wait(EFFECT);
    let ready = replica(&mut stage, |replica| replica.setup[typescript].is_ready());
    assert!(ready, "the install makes the line ready");
    assert!(!is_there(&mut stage, ("setup-install", typescript)));
}

#[test]
fn the_app_asks_once_for_what_is_missing() {
    let mut stage = open("setup-asked");
    assert!(is_there(&mut stage, "setup-open"));
    assert!(is_there(&mut stage, "setup-unfinished"), "the settings keep a square after the toast");
    stage.click("setup-open");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "setup-status"), "the page opens");
    assert!(!is_there(&mut stage, "setup-open"), "the toast goes with the open page");
    stage.press("alt-left");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "setup-open"), "it does not come back in this run");
}

#[test]
fn a_ready_computer_has_no_row_and_no_toast() {
    let mut stage = open("setup-ready");
    assert_eq!(label(&mut stage, "setup-status"), "All the parts are ready.");
    let marks = ["setup-open", "setup-count", "setup-unfinished"];
    assert!(marks.into_iter().all(|mark| !is_there(&mut stage, mark)));
    assert!(is_there(&mut stage, "setup-start"), "the page leads to a first thread");
}

#[test]
fn the_first_start_goes_on_with_the_setup() {
    let mut stage = open("welcome-first");
    stage.click(("found", 0usize));
    stage.click("create");
    stage.wait(EFFECT);
    assert_eq!(replica(&mut stage, |replica| replica.workspaces.len()), 1);
    assert!(is_there(&mut stage, "setup-status"), "the page of the setup follows the first workspace");
    assert!(!is_there(&mut stage, "setup-open"), "no toast on top of the page");
}

#[test]
fn a_workspace_that_the_engine_refuses_can_be_made_again() {
    let (engine, mut stage) = Engine::open(Demo::empty(), Page::Welcome);
    stage.wait(ANSWER);
    stage.click(("found", 0usize));
    engine.on.set(|frame| match frame {
        ToEngine::Command { command: Command::CreateWorkspace { .. }, .. } => Does::Refuses,
        _ => Does::Answers,
    });
    let count = |stage: &mut Stage| replica(stage, |replica| replica.workspaces.len());
    stage.click("create");
    stage.wait(EFFECT);
    assert_eq!(count(&mut stage), 0);
    engine.on.set(|_| Does::Answers);
    stage.click("create");
    stage.wait(EFFECT);
    assert_eq!(count(&mut stage), 1);
}

#[test]
fn enter_in_the_name_makes_the_workspace() {
    let mut stage = open("welcome-first");
    stage.click("workspace-name");
    stage.write("Support");
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(replica(&mut stage, |replica| replica.workspaces.len()), 0, "a workspace has a repo");
    stage.click(("found", 0usize));
    stage.click("workspace-name");
    stage.press("enter");
    stage.wait(EFFECT);
    let names: Vec<_> =
        replica(&mut stage, |replica| replica.workspaces.values().map(|one| one.name.clone()).collect());
    assert_eq!(names, ["Support"]);
}

#[test]
fn the_settings_lead_back_to_the_page() {
    let mut stage = open("settings-about");
    stage.click("open-setup");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "setup-status"));
}
