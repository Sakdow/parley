//! The workspaces of the window: a change that the user does not wait for, the end of a workspace and a long list.

use crate::{common::*, sidebar::opened};
use demo::Demo;
use protocol::*;
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page,
    go::{Go, Open, Overlay, Target},
};

fn ms(time: u64) -> Duration {
    Duration::from_millis(time)
}

fn band(stage: &mut Stage) -> String {
    label(stage, "workspace")
}

fn go(stage: &mut Stage, target: Target) {
    stage.in_window(|window, cx| window.dispatch_action(Box::new(Go(target)), cx));
}

fn enter(stage: &mut Stage, workspace: &str) {
    go(stage, Target::Workspace(Some(workspace.into())));
}

fn workspace(id: &str, name: &str) -> Change {
    Change::Workspace(Workspace {
        id: id.into(),
        name: name.into(),
        repos: Vec::new(),
        opened_at: Timestamp(0),
        look: WorkspaceLook::default(),
    })
}

fn with_workspaces(names: impl IntoIterator<Item = String>) -> Demo {
    let mut demo = Demo::new();
    for (at, name) in names.into_iter().enumerate() {
        demo.put(workspace(&format!("ws_{at:02}"), &name));
    }
    demo
}

/// The window of a new thread is open. Its field has the id of the field of the page Work, so the test counts them.
fn writes(stage: &mut Stage) -> bool {
    stage.in_window(|window, _| gpui_kit::base::test_support::find_all(window, &[], &"ask".into()).len()) > 1
}

#[test]
fn what_the_user_opens_during_the_change_of_workspace_stays_open() {
    let mut stage = opened(with_workspaces(["Second".to_string()]), Page::Work);
    moves(&mut stage);
    enter(&mut stage, "ws_00");
    frames(&mut stage, ms(100));
    stage.in_window(|window, cx| window.dispatch_action(Box::new(Open(Overlay::Ask)), cx));
    frames(&mut stage, ms(50));
    assert!(writes(&mut stage), "the window of a new thread is open");
    stage.write("Fix the button");
    frames(&mut stage, ms(700));
    assert!(band(&mut stage).contains("Second"));
    assert!(writes(&mut stage), "the change closed what the user wrote in");
}

#[test]
fn a_page_that_the_user_asks_for_during_the_change_of_workspace_is_the_one_that_shows() {
    let mut stage = opened(with_workspaces(["Second".to_string()]), Page::Work);
    moves(&mut stage);
    enter(&mut stage, "ws_00");
    frames(&mut stage, ms(100));
    go(&mut stage, Target::Reviews);
    frames(&mut stage, ms(700));
    assert!(band(&mut stage).contains("Second"));
    let selected = stage.find("nav-reviews").and_then(|row| row.selected());
    assert_eq!(selected, Some(true), "the user asked for Reviews and the page Work is there");
}

#[test]
fn a_workspace_that_the_user_deletes_in_its_settings_leaves_another_workspace() {
    let mut stage = open("settings-workspaces-end");
    let before = replica(&mut stage, |replica| replica.workspaces.len());
    stage.click("remove-now");
    stage.wait(EFFECT);
    let after = replica(&mut stage, |replica| replica.workspaces.len());
    assert!(before == 2 && after == 1, "{before} workspaces, then {after}");
    let said = band(&mut stage);
    assert!(!said.contains("none"), "a workspace is left and the window shows {said:?}");
}

#[test]
fn a_new_workspace_stays_in_reach_with_thirty_workspaces() {
    let mut stage = opened(with_workspaces((0..30).map(|at| format!("Team {at:02}"))), Page::Work);
    stage.click("workspace");
    stage.wait(EFFECT);
    for id in ["change-look", "new-workspace"] {
        let row = stage.find(id).expect("the row is in the list").bounds();
        assert!(row.bottom() < px(900.), "{id} is at {:?}, and the window ends at 900", row.top());
    }
}
