//! A new version of the app: its steps beside the mark, its button, and what Settings, About says about it.

use crate::{common::*, engine::Engine};
use demo::{Demo, NOW};
use protocol::{
    AppUpdate, Change, Command, Live, Query, Reply, Thread, ThreadStatus, UpdateState, UpdateStep, wire::FromEngine,
    wire::ToEngine,
};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page,
    client::{Ask as _, Incoming},
    go::{Go, Section, Target},
    screens,
};

const VERSION: &str = "2026.12.20.8";
/// The lines of the menu of a restart that waits.
const NOW_ITEM: usize = 0;
const CANCEL_ITEM: usize = 1;
/// A part of the download of the demo.
const PART: Duration = Duration::from_millis(250);

/// An installed app whose releases have a new version.
fn with_release(automatic: bool, fails: Option<&str>) -> (Engine, Stage) {
    let mut demo = Demo::new();
    let Some(FromEngine::Reply { result: Ok(Reply::Snapshot(state)), .. }) =
        demo.handle(ToEngine::Query { id: "state".into(), query: Query::Snapshot }).pop()
    else {
        panic!("the demo gives the state")
    };
    let mut settings = state.settings.clone();
    settings.update.automatic = automatic;
    demo.put(Change::Settings(settings.into()));
    demo.twist.release = Some(VERSION.into());
    demo.twist.no_release = fails.map(Into::into);
    let (engine, mut stage) = Engine::open(demo, Page::Thread("th_bug".into()));
    screens::installed(&mut stage);
    (engine, stage)
}

fn says(engine: &Engine, stage: &mut Stage, state: UpdateState) {
    engine.live(stage, Live::Update(AppUpdate { state, failed: None, looked_at: Some(NOW) }));
}

fn running(step: UpdateStep) -> UpdateState {
    UpdateState::Running { version: VERSION.into(), step }
}

fn ready() -> UpdateState {
    UpdateState::Ready { version: VERSION.into() }
}

fn installs(engine: &Engine) -> usize {
    engine.heard.borrow().iter().filter(|command| matches!(command, Command::InstallUpdate)).count()
}

#[test]
fn a_new_version_installs_alone_beside_the_mark_until_a_restart() {
    let (engine, mut stage) = with_release(true, None);
    assert!(!is_there(&mut stage, "update-step") && !is_there(&mut stage, "update-restart"));
    command(&mut stage, Command::CheckUpdate);
    assert_eq!(label(&mut stage, "update-step"), "Updating", "nothing is here yet");
    let mut steps = vec![label(&mut stage, "update-step")];
    while !is_there(&mut stage, "update-restart") {
        engine.pass(&mut stage, PART);
        if is_there(&mut stage, "update-step") {
            steps.push(label(&mut stage, "update-step"));
        }
        assert!(steps.len() < 40, "it ends: {steps:?}");
        assert!(act(&mut stage).is_none(), "no notification comes for it");
    }
    assert!(steps.contains(&"Updating 28%".to_string()), "the part of the download shows: {steps:?}");
    assert_eq!(label(&mut stage, "update-restart"), "Restart");
}

#[test]
fn without_automatic_updates_a_button_starts_the_same_way() {
    let (engine, mut stage) = with_release(false, None);
    command(&mut stage, Command::CheckUpdate);
    assert_eq!(label(&mut stage, "update-take"), "Update");
    engine.pass(&mut stage, PART * 20);
    assert!(is_there(&mut stage, "update-take"), "it waits for the user");
    stage.wait(Duration::from_millis(400));
    stage.click("update-take");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "update-take") && is_there(&mut stage, "update-step"));
    assert_eq!(installs(&engine), 1);
    engine.pass(&mut stage, PART * 20);
    assert!(is_there(&mut stage, "update-restart"));
}

#[test]
fn a_failure_shows_nothing_in_the_top_bar_and_its_reason_in_about() {
    let why = "The server of the releases does not answer";
    let (engine, mut stage) = with_release(true, Some(why));
    command(&mut stage, Command::CheckUpdate);
    assert!(is_there(&mut stage, "update-step"));
    engine.pass(&mut stage, PART * 20);
    for id in ["update-step", "update-take", "update-restart"] {
        assert!(!is_there(&mut stage, id), "{id} is on the screen after a failure");
    }
    assert!(act(&mut stage).is_none());
    dispatch(&mut stage, Go(Target::Settings(Section::About)));
    assert!(is_there(&mut stage, "update-failed"));
    stage.click("update-check");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "about-running"), "the next try clears the reason");
}

#[test]
fn a_failure_with_the_updates_by_hand_gives_the_button_back() {
    let (engine, mut stage) = with_release(false, Some("The disk is full"));
    command(&mut stage, Command::CheckUpdate);
    stage.click("update-take");
    engine.pass(&mut stage, PART * 20);
    assert!(is_there(&mut stage, "update-take"), "the user can try again");
}

#[test]
fn an_engine_that_stops_ends_the_install_and_leaves_a_version_that_is_ready() {
    let (engine, mut stage) = with_release(true, None);
    says(&engine, &mut stage, running(UpdateStep::Downloading { percent: Some(42) }));
    assert_eq!(label(&mut stage, "update-step"), "Updating 42%");
    engine.lose(&mut stage);
    assert!(!is_there(&mut stage, "update-step"), "nothing downloads any more");
}

#[test]
fn a_fast_install_still_shows_each_step() {
    let (engine, mut stage) = with_release(true, None);
    says(&engine, &mut stage, running(UpdateStep::Downloading { percent: Some(90) }));
    moves(&mut stage);
    for state in [running(UpdateStep::Checking), running(UpdateStep::Installing), ready()] {
        engine.come(Incoming::Frame(Box::new(FromEngine::Live(Live::Update(AppUpdate {
            state,
            failed: None,
            looked_at: Some(NOW),
        })))));
    }
    let mut steps: Vec<String> = Vec::new();
    for _ in 0..40 {
        stage.wait(Duration::from_millis(100));
        let id = if is_there(&mut stage, "update-restart") { "update-restart" } else { "update-step" };
        let step = label(&mut stage, id);
        if steps.last() != Some(&step) {
            steps.push(step);
        }
    }
    assert_eq!(steps, ["Updating 90%", "Checking", "Installing", "Restart"]);
}

#[test]
fn a_button_that_comes_under_the_pointer_takes_no_click_at_first() {
    let (engine, mut stage) = with_release(false, None);
    moves(&mut stage);
    engine.come(Incoming::Frame(Box::new(FromEngine::Live(Live::Update(AppUpdate {
        state: UpdateState::Offered { version: VERSION.into() },
        failed: None,
        looked_at: Some(NOW),
    })))));
    stage.wait(ANSWER);
    stage.wait(Duration::from_millis(200));
    stage.click("update-take");
    stage.wait(ANSWER);
    assert_eq!(installs(&engine), 0);
    stage.wait(Duration::from_millis(400));
    stage.click("update-take");
    stage.wait(ANSWER);
    assert_eq!(installs(&engine), 1);
}

#[test]
fn the_bar_has_the_same_places_during_the_whole_download() {
    let (engine, mut stage) = with_release(true, None);
    let left = |stage: &mut Stage| stage.find("toggle-sidebar").expect("the button").bounds().left();
    let mut places = Vec::new();
    for percent in [None, Some(4), Some(42), Some(100)] {
        says(&engine, &mut stage, running(UpdateStep::Downloading { percent }));
        places.push(left(&mut stage));
    }
    says(&engine, &mut stage, ready());
    places.push(left(&mut stage));
    assert!(places.windows(2).all(|two| two[0] == two[1]), "{places:?}");
}

#[test]
fn the_choice_of_automatic_updates_is_saved_and_looks_at_once() {
    let mut stage = open("settings-about");
    let is_on = |stage: &mut Stage| stage.update(|cx| cx.replica().settings.update.automatic);
    assert!(is_on(&mut stage), "the app updates itself without a choice");
    stage.click("automatic");
    stage.wait(ANSWER);
    stage.wait(ANSWER);
    assert!(!is_on(&mut stage));
    stage.click("automatic");
    stage.wait(ANSWER);
    stage.wait(ANSWER);
    assert!(is_on(&mut stage) && is_there(&mut stage, "update-latest"));
}

#[test]
fn about_shows_the_same_state_as_the_top_bar() {
    for (screen, row) in [
        ("settings-about-offered", "about-offered"),
        ("settings-about-running", "about-running"),
        ("settings-about-ready", "about-ready"),
        ("settings-about-failed", "update-failed"),
    ] {
        assert!(is_there(&mut open(screen), row), "{screen}");
    }
    let mut stage = open("settings-about-offered");
    stage.click("about-update");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "about-running") && is_there(&mut stage, "update-step"));
}

#[test]
fn an_update_that_did_not_start_says_it_until_the_user_closes_it() {
    let mut stage = open("update-undone");
    assert!(stage.find("undone-view").is_some(), "the window that opens again says it");
    stage.click("undone-close");
    stage.wait(ANSWER);
    assert!(stage.find("undone-view").is_none(), "close ends the message");
}

#[test]
fn view_opens_about_where_try_again_looks_for_the_version_again() {
    let mut stage = open("update-undone");
    stage.click("undone-view");
    stage.wait(ANSWER);
    assert!(stage.find("undone-view").is_none(), "the message goes once it is read");
    assert!(stage.find("update-skipped").is_some(), "About names the version that did not start");
    stage.click("update-again");
    stage.wait(ANSWER);
    assert!(stage.find("update-skipped").is_none(), "the updates take the version again");
    assert!(stage.find("update-latest").is_some(), "the engine looked at once");
}

#[test]
fn a_restart_waits_for_the_end_of_the_work_of_claude() {
    let (engine, mut stage) = with_release(true, None);
    says(&engine, &mut stage, ready());
    stage.wait(Duration::from_millis(400));
    stage.click("update-restart");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "update-pending"), "Restart pending", "the threads of the demo work");
    assert!(!is_there(&mut stage, "update-restart") && act(&mut stage).is_none(), "no notification comes for it");
    stage.click("update-pending");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("restart-menu", NOW_ITEM)), "the user can restart without the wait");

    end_the_work(&engine, &mut stage);
    // The test is not an installation, so no new window opens and the bar proposes the restart again.
    assert!(is_there(&mut stage, "update-restart"), "the wait ended with the work");
    assert!(!is_there(&mut stage, ("restart-menu", NOW_ITEM)) && !is_there(&mut stage, "update-pending"));
}

#[test]
fn the_user_cancels_a_restart_that_waits() {
    let mut stage = open("update-waits");
    stage.click(("restart-menu", CANCEL_ITEM));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "update-restart") && !is_there(&mut stage, "update-pending"));

    let mut stage = open("settings-about-waits");
    assert!(is_there(&mut stage, "about-waits") && is_there(&mut stage, "about-restart-now"));
    stage.click("about-cancel");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "about-ready") && is_there(&mut stage, "update-restart"));
}

/// Each thread ends its turn and its commands.
fn end_the_work(engine: &Engine, stage: &mut Stage) {
    let threads: Vec<Thread> = replica(stage, |replica| replica.threads.values().cloned().collect());
    for thread in threads {
        engine.put(stage, Change::Thread(Thread { status: ThreadStatus::Idle, launched: 0, ..thread }));
    }
    stage.wait(EFFECT);
}
