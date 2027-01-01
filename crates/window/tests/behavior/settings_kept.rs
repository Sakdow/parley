//! What the settings keep and what goes back: a change from elsewhere, a refusal, an engine that is away.

use crate::{
    common::*,
    engine::{Does, Engine},
};
use demo::{Demo, NOW};
use protocol::{
    wire::{FromEngine, ToEngine},
    *,
};
use stage::Stage;
use window::{
    Page,
    client::Incoming,
    go::{Go, Section, Target},
};

const SUPPORT: &str = "ws_support";

fn page(section: Section) -> (Engine, Stage) {
    shown(Demo::new(), section)
}

/// The window is in front of the user, so a field knows when they leave it.
fn shown(demo: Demo, section: Section) -> (Engine, Stage) {
    let (engine, mut stage) = Engine::open(demo, Page::Settings(section));
    stage.in_window(|window, _| window.activate_window());
    stage.wait(EFFECT);
    (engine, stage)
}

fn to(stage: &mut Stage, section: Section) {
    dispatch(stage, Go(Target::Settings(section)));
    stage.wait(EFFECT);
}

fn refuses(frame: &ToEngine) -> Does {
    if matches!(frame, ToEngine::Command { .. }) { Does::Refuses } else { Does::Answers }
}

fn waits(frame: &ToEngine) -> Does {
    if matches!(frame, ToEngine::Command { .. }) { Does::Waits } else { Does::Answers }
}

fn settings(stage: &mut Stage) -> Settings {
    replica(stage, |replica| replica.settings.clone())
}

fn elsewhere(engine: &Engine, stage: &mut Stage, change: impl FnOnce(&mut Settings)) {
    let mut now = settings(stage);
    change(&mut now);
    engine.put(stage, Change::Settings(now.into()));
}

/// The text of the field of this name.
fn value(stage: &mut Stage, name: &str) -> String {
    let all = stage.in_window(|window, _| gpui_kit::base::test_support::snapshots(window));
    let found = all.iter().find(|one| one.label() == Some(name) && one.value().is_some());
    found.and_then(|one| one.value()).unwrap_or_else(|| panic!("no value in the field {name}")).to_string()
}

/// Clicks in the field of this name. Its text element has the same id in each field.
fn enter(stage: &mut Stage, name: &str) {
    use ui::prelude::*;
    let all = stage.in_window(|window, _| gpui_kit::base::test_support::snapshots(window));
    let found = all.iter().find(|one| one.label() == Some(name) && one.visible());
    let position = found.unwrap_or_else(|| panic!("no field {name}")).bounds().center();
    let (button, modifiers, click_count) = (MouseButton::Left, Modifiers::default(), 1);
    let down = MouseDownEvent { button, position, modifiers, click_count, first_mouse: false };
    stage.in_window(|window, cx| window.dispatch_event(PlatformInput::MouseDown(down), cx));
    let up = MouseUpEvent { button, position, modifiers, click_count };
    stage.in_window(|window, cx| window.dispatch_event(PlatformInput::MouseUp(up), cx));
    stage.wait(ANSWER);
}

/// The user writes this text in the field, then leaves it.
fn write(stage: &mut Stage, name: &str, text: &str) {
    enter(stage, name);
    stage.press("ctrl-a");
    stage.write(text);
    stage.press("tab");
    stage.wait(EFFECT);
}

#[test]
fn a_field_that_the_engine_refuses_goes_back() {
    let (engine, mut stage) = page(Section::Workspaces);
    engine.on.set(refuses);
    write(&mut stage, "Workspace name", "Helpdesk");
    assert_eq!(value(&mut stage, "Workspace name"), "Support");

    to(&mut stage, Section::Reviews);
    let before = settings(&mut stage).forge.url.unwrap();
    write(&mut stage, "Forge URL", "https://refused.example.test");
    assert_eq!(value(&mut stage, "Forge URL"), before);
}

#[test]
fn a_value_that_changes_elsewhere_stays_when_the_user_wrote_nothing() {
    let (engine, mut stage) = page(Section::Workspaces);
    enter(&mut stage, "Workspace name");
    let known = replica(&mut stage, |replica| replica.workspaces[&SUPPORT.into()].clone());
    engine.put(&mut stage, Change::Workspace(Workspace { name: "Helpdesk".into(), ..known }));
    stage.press("tab");
    stage.wait(EFFECT);
    assert_eq!(replica(&mut stage, |replica| replica.workspaces[&SUPPORT.into()].name.clone()), "Helpdesk");

    to(&mut stage, Section::Reviews);
    enter(&mut stage, "Forge URL");
    elsewhere(&engine, &mut stage, |s| s.forge.url = Some("https://new.example.test".into()));
    stage.press("tab");
    stage.wait(EFFECT);
    assert_eq!(settings(&mut stage).forge.url.as_deref(), Some("https://new.example.test"));
}

#[test]
fn a_wrong_address_stays_with_its_reason() {
    let (engine, mut stage) = page(Section::Reviews);
    let before = settings(&mut stage).forge.url;
    write(&mut stage, "Forge URL", "git.example.test");
    elsewhere(&engine, &mut stage, |s| s.trace = true);
    assert_eq!(value(&mut stage, "Forge URL"), "git.example.test");
    assert_eq!(settings(&mut stage).forge.url, before);
    write(&mut stage, "Forge URL", "https://right.example.test/");
    assert_eq!(value(&mut stage, "Forge URL"), "https://right.example.test");
}

fn checks(engine: &Engine) -> usize {
    engine.heard.borrow().iter().filter(|one| matches!(one, Command::CheckTickets)).count()
}

#[test]
fn check_now_works_again_after_a_refusal_and_after_a_stop() {
    for stops in [false, true] {
        let (engine, mut stage) = page(Section::Tickets);
        engine.on.set(if stops { waits } else { refuses });
        stage.click("check-tracker");
        stage.wait(EFFECT);
        engine.on.set(|_| Does::Answers);
        if stops {
            engine.lose(&mut stage);
            engine.come(Incoming::Connected);
            stage.wait(EFFECT);
        }
        stage.click("check-tracker");
        stage.wait(EFFECT);
        assert_eq!(checks(&engine), 2);
    }
}

/// The plain texts of a page are in no list that a test can read, so the images are the proof.
#[test]
fn a_read_of_jira_shows_when_the_page_opens_after_it() {
    for refusal in [Some(Refusal::new(RefusalCode::Failed, "Jira refused the token.")), None] {
        let read = Live::TrackerRead(TrackerRead { at: NOW, tickets: 12, refusal });
        let (engine, mut stage) = page(Section::About);
        engine.live(&mut stage, read.clone());
        to(&mut stage, Section::Tickets);
        let before = stage.image().unwrap().into_raw();
        engine.live(&mut stage, read);
        stage.wait(EFFECT);
        assert!(before == stage.image().unwrap().into_raw());
    }
}

#[test]
fn a_choice_without_the_engine_keeps_the_ones_after_it() {
    let (engine, mut stage) = shown(Demo::unset(), Section::Setup);
    engine.lose(&mut stage);
    to(&mut stage, Section::Notifications);
    let before = settings(&mut stage);
    stage.click("remarks");
    stage.wait(ANSWER);
    to(&mut stage, Section::Setup);
    let later = (0..8usize).find(|at| is_there(&mut stage, ("setup-later", *at))).unwrap();
    stage.click(("setup-later", later));
    stage.wait(ANSWER);
    engine.come(Incoming::Connected);
    stage.wait(EFFECT);
    to(&mut stage, Section::Notifications);
    stage.click("turns");
    stage.wait(EFFECT);
    let after = settings(&mut stage);
    assert_eq!(after.setup_later.len(), before.setup_later.len() + 1);
    assert_eq!((after.notify.remarks, after.notify.turns), (!before.notify.remarks, !before.notify.turns));
}

#[test]
fn a_change_from_elsewhere_after_the_one_of_the_user_stays() {
    let (engine, mut stage) = page(Section::Notifications);
    let before = settings(&mut stage);
    engine.on.set(waits);
    stage.click("remarks");
    stage.wait(ANSWER);
    let mut first = before.clone();
    first.notify.remarks = !before.notify.remarks;
    let mut then = first.clone();
    then.notify.turns = !before.notify.turns;
    engine.put_all(&mut stage, vec![Change::Settings(first.into()), Change::Settings(then.into())]);
    engine.on.set(|_| Does::Answers);
    stage.click("todos");
    stage.wait(EFFECT);
    assert_eq!(settings(&mut stage).notify.turns, !before.notify.turns);
}

#[test]
fn a_settings_file_with_an_error_shows_on_each_page_until_it_is_correct() {
    let (engine, mut stage) = page(Section::Appearance);
    let file = |problem| Live::SettingsFile(SettingsFile { path: "/config/settings.json".into(), problem });
    assert!(!is_there(&mut stage, "settings-file"));
    engine.live(&mut stage, file(Some(SettingsProblem::NotReadable { reason: "expected value at line 4".into() })));
    for section in [Section::Appearance, Section::Engine, Section::About] {
        to(&mut stage, section);
        assert!(is_there(&mut stage, "open-settings-file"), "{section:?}");
    }
    engine.live(&mut stage, file(None));
    assert!(!is_there(&mut stage, "settings-file"));
}

#[test]
fn the_question_before_a_delete_goes_with_its_workspace() {
    let (engine, mut stage) = page(Section::Workspaces);
    stage.reach("section", "remove");
    stage.scroll("section", 60.);
    stage.click("remove");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "remove-now"));
    engine.put(&mut stage, Change::WorkspaceGone(SUPPORT.into()));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "remove-now"));
}

#[test]
fn a_time_of_the_file_that_the_menu_does_not_have_shows_as_it_is() {
    let mut demo = Demo::new();
    let snapshot = demo.handle(ToEngine::Query { id: RequestId::new(), query: Query::Snapshot }).pop();
    let Some(FromEngine::Reply { result: Ok(Reply::Snapshot(snapshot)), .. }) = snapshot else { panic!("no state") };
    let mut settings = snapshot.settings;
    settings.tracker.poll_secs = 30;
    demo.put(Change::Settings(settings.into()));
    let (_engine, mut stage) = shown(demo, Section::Tickets);
    stage.click("change-tracker");
    stage.wait(ANSWER);
    stage.reach("section", "poll-tickets");
    assert_eq!(label(&mut stage, "poll-tickets"), "Every 30 seconds");
}
