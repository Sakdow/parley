//! The sign of a workspace: the band at the top of the sidebar, the list that it opens and the line along the top.

use crate::common::*;
use protocol::{Command, ImageSlot, WorkspaceLook};
use stage::Stage;
use std::path::PathBuf;

#[test]
fn the_band_lists_the_workspaces_and_a_click_moves_the_window() {
    let mut stage = open("thread");
    assert_eq!(label(&mut stage, "workspace"), "Workspace Support, switch");
    stage.click("workspace");
    assert!(is_there(&mut stage, ("workspaces", 1usize)), "the list shows each workspace");
    stage.click(("workspaces", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, "workspace"), "Workspace Personal, switch");
}

#[test]
fn the_line_along_the_top_follows_the_look_of_the_workspace() {
    let mut stage = open("thread");
    assert!(is_there(&mut stage, "top-line") && is_there(&mut stage, "workspace-crumb"));
    let look = WorkspaceLook { top_line: false, ..WorkspaceLook::default() };
    command(&mut stage, Command::SetWorkspaceLook { workspace: "ws_support".into(), look });
    assert!(!is_there(&mut stage, "top-line"));
    assert!(is_there(&mut stage, "workspace-crumb"), "the top bar still names the workspace");
}

#[test]
fn the_look_changes_from_the_band_without_leaving_the_thread() {
    let mut stage = open("thread");
    let look = |stage: &mut Stage| replica(stage, |replica| replica.workspaces[&"ws_support".into()].look.clone());
    stage.click("workspace");
    stage.click("change-look");
    assert!(is_there(&mut stage, "look-panel") && !is_there(&mut stage, ("workspaces", 0usize)));
    stage.click(("look-hue", 3usize));
    stage.click("look-shuffle");
    stage.wait(ANSWER);
    assert_eq!((look(&mut stage).hue, look(&mut stage).emblem), (Some(3), 1));
    assert!(is_there(&mut stage, "look-panel"), "the panel stays open for the next change");
    stage.click("look-back");
    assert!(is_there(&mut stage, ("workspaces", 0usize)), "the arrow goes back to the list");
    stage.click("change-look");
    stage.click("look-settings");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "look-panel") && is_there(&mut stage, "look"));
}

#[test]
fn escape_closes_what_opens_under_the_band() {
    let mut stage = open("thread");
    stage.click("workspace");
    assert!(is_there(&mut stage, ("workspaces", 0usize)));
    stage.press("escape");
    assert!(!is_there(&mut stage, ("workspaces", 0usize)));

    stage.click("workspace");
    stage.click("change-look");
    assert!(is_there(&mut stage, "look-panel"));
    stage.press("escape");
    assert!(!is_there(&mut stage, "look-panel"));
}

#[test]
fn an_image_takes_the_place_of_the_art_and_moves_a_point_at_a_time() {
    let mut stage = open("thread");
    let band =
        |stage: &mut Stage| replica(stage, |replica| replica.workspaces[&"ws_support".into()].look.band_image.clone());
    let source = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images/folder-light.png"));
    command(&mut stage, Command::SetWorkspaceImage { workspace: "ws_support".into(), slot: ImageSlot::Band, source });
    stage.wait(EFFECT);
    assert!(band(&mut stage).is_some(), "the engine keeps the image");
    stage.click("workspace");
    stage.click("change-look");
    assert!(is_there(&mut stage, "look-band-zoom-value") && is_there(&mut stage, "look-band-x-value"));
    stage.click("look-band-zoom-more");
    stage.click("look-band-x-less");
    stage.wait(ANSWER);
    let image = band(&mut stage).unwrap_or_default();
    assert_eq!((image.zoom, image.x, image.y), (105, -1, 0));
    stage.click(("look-art", 1usize));
    stage.wait(ANSWER);
    assert_eq!(band(&mut stage), None, "an art replaces the image");
    assert!(!is_there(&mut stage, "look-band-zoom-value") && !is_there(&mut stage, "look-band-remove"));
}

#[test]
fn remove_brings_back_the_emblem_that_the_name_gives() {
    let mut stage = open("thread");
    let emblem = |stage: &mut Stage| {
        replica(stage, |replica| replica.workspaces[&"ws_support".into()].look.emblem_image.clone())
    };
    let source = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images/folder-dark.png"));
    let workspace = "ws_support".into();
    command(&mut stage, Command::SetWorkspaceImage { workspace, slot: ImageSlot::Emblem, source });
    stage.wait(EFFECT);
    stage.click("workspace");
    stage.click("change-look");
    assert!(!is_there(&mut stage, "look-shuffle"), "an image has no shapes to shuffle");
    stage.click("look-emblem-y-more");
    stage.wait(ANSWER);
    assert_eq!(emblem(&mut stage).map(|image| image.y), Some(1));
    stage.click("look-emblem-remove");
    stage.wait(ANSWER);
    assert_eq!(emblem(&mut stage), None);
    assert!(is_there(&mut stage, "look-shuffle"));
}
