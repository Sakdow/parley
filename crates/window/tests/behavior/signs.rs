//! The sign of a workspace: the band at the top of the sidebar, the list that it opens and the line along the top.

use crate::common::*;
use protocol::{Command, ImageSlot, WorkspaceLook};
use stage::Stage;
use std::path::PathBuf;
use ui::prelude::*;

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

fn look(stage: &mut Stage) -> WorkspaceLook {
    replica(stage, |replica| replica.workspaces[&"ws_support".into()].look.clone())
}

fn change_look(stage: &mut Stage) {
    stage.click("workspace");
    stage.click("change-look");
    stage.wait(EFFECT);
}

fn set_image(stage: &mut Stage, slot: ImageSlot, name: &str) {
    let source = PathBuf::from(format!("{}/tests/images/{name}", env!("CARGO_MANIFEST_DIR")));
    command(stage, Command::SetWorkspaceImage { workspace: "ws_support".into(), slot, source });
    stage.wait(EFFECT);
}

/// Presses the mouse on an element and releases it further, by steps.
fn drag(stage: &mut Stage, id: impl Into<ElementId>, far: Point<Pixels>) {
    let start = stage.find(id).expect("the element is there").bounds().center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let down = MouseDownEvent { button, position: start, modifiers, click_count: 1, first_mouse: false };
    let mut events = vec![PlatformInput::MouseDown(down)];
    events.extend((1..=4u8).map(|step| {
        let position = start + far * (f32::from(step) / 4.);
        PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button: Some(button), modifiers })
    }));
    events.push(PlatformInput::MouseUp(MouseUpEvent { button, position: start + far, modifiers, click_count: 1 }));
    for event in events {
        stage.in_window(|window, cx| window.dispatch_event(event, cx));
        stage.settle();
    }
    stage.wait(ANSWER);
}

#[test]
fn change_look_opens_the_page_of_this_workspace() {
    let mut stage = open("thread");
    change_look(&mut stage);
    assert!(is_there(&mut stage, ("look-scene", 0usize)) && !is_there(&mut stage, ("workspaces", 0usize)));
    stage.click(("look-hue", 3usize));
    stage.reach("section", "look-shuffle");
    stage.click("look-shuffle");
    stage.wait(ANSWER);
    assert_eq!((look(&mut stage).hue, look(&mut stage).emblem), (Some(3), 1));
    stage.press("alt-left");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "settings-find"), "the page goes");
    assert!(is_there(&mut stage, "send"), "the thread comes back");
}

#[test]
fn escape_closes_the_list_under_the_band() {
    let mut stage = open("thread");
    stage.click("workspace");
    assert!(is_there(&mut stage, ("workspaces", 0usize)));
    stage.press("escape");
    assert!(!is_there(&mut stage, ("workspaces", 0usize)));
}

#[test]
fn a_banner_is_one_click_and_none_is_a_choice() {
    let mut stage = open("settings-workspaces");
    let picked =
        |stage: &mut Stage| (0..5usize).find(|at| stage.find(("look-scene", *at)).unwrap().selected() == Some(true));
    assert_eq!(picked(&mut stage), Some(0), "the name gives the first banner");
    stage.click(("look-scene", 1usize));
    stage.wait(ANSWER);
    assert_eq!((look(&mut stage).scene.as_deref(), picked(&mut stage)), (Some("koi"), Some(1)));
    stage.click("look-plain");
    stage.wait(ANSWER);
    assert_eq!(picked(&mut stage), None);
    assert_eq!(look(&mut stage).scene, None);
    stage.click(("look-scene", 3usize));
    stage.wait(ANSWER);
    assert_eq!(picked(&mut stage), Some(3), "a banner comes back after none");
}

#[test]
fn each_banner_of_the_choice_shows_its_motion() {
    let mut stage = open("settings-workspaces");
    let cards = |stage: &mut Stage| {
        let image = stage.image().unwrap();
        let card = |at: usize| {
            let place = stage.find(("look-scene", at)).unwrap().bounds();
            let [x, y, wide] = [place.left(), place.top(), place.size.width].map(|side| (f32::from(side) * 2.) as u32);
            let row = |y: u32| (x..x + wide).map(move |x| (x, y));
            let points = (y..y + (size::BAND * 2.) as u32).flat_map(row);
            points.map(|(x, y)| image.get_pixel(x, y).0).collect::<Vec<_>>()
        };
        [0usize, 1, 2, 3, 4].map(card)
    };
    stage.wait(EFFECT);
    let still = cards(&mut stage);
    stage.wait(EFFECT);
    let after = cards(&mut stage);
    let same: Vec<bool> = still.iter().zip(&after).map(|(first, then)| first == then).collect();
    assert_eq!(same, [true; 5], "without motion they stay");
    stage.in_window(|window, _| window.activate_window());
    moves(&mut stage);
    frames(&mut stage, EFFECT);
    let first = cards(&mut stage);
    frames(&mut stage, EFFECT * 3);
    let then = cards(&mut stage);
    let moved: Vec<bool> = first.iter().zip(&then).map(|(first, then)| first != then).collect();
    assert_eq!(moved, [true; 5]);
}

#[test]
fn an_image_takes_the_place_of_the_scene_and_stays_in_the_choice() {
    let mut stage = open("thread");
    set_image(&mut stage, ImageSlot::Band, "folder-light.png");
    assert!(look(&mut stage).band_image.is_some(), "the engine keeps the image");
    change_look(&mut stage);
    stage.reach("section", "look-band-remove");
    assert_eq!(stage.find("look-own").unwrap().selected(), Some(true));
    drag(&mut stage, "look-own", point(px(20.), px(-8.)));
    drag(&mut stage, "look-band-zoom", point(px(30.), px(0.)));
    stage.press("tab");
    let image = look(&mut stage).band_image.unwrap_or_default();
    assert_eq!((image.x, image.y), (20, -8), "the picture follows the mouse in its card");
    assert!(image.zoom > 200, "{}", image.zoom);

    stage.click(("look-scene", 2usize));
    stage.wait(ANSWER);
    let after = look(&mut stage);
    assert_eq!((after.band_image, after.scene.as_deref()), (None, Some("jellyfish")), "a scene hides the image");
    assert_eq!(after.kept_image.as_ref(), Some(&image), "with its zoom and its place");
    stage.click("look-own");
    stage.wait(ANSWER);
    assert_eq!((look(&mut stage).band_image, look(&mut stage).kept_image), (Some(image), None), "one click shows it");

    stage.click("look-band-remove");
    stage.wait(ANSWER);
    assert_eq!((look(&mut stage).band_image, look(&mut stage).kept_image), (None, None));
    assert!(
        !is_there(&mut stage, "look-own") && is_there(&mut stage, "look-band-image"),
        "the empty card asks for one"
    );
}

#[test]
fn remove_brings_back_the_emblem_that_the_name_gives() {
    let mut stage = open("thread");
    set_image(&mut stage, ImageSlot::Emblem, "folder-dark.png");
    change_look(&mut stage);
    stage.reach("section", "look-emblem-y-more");
    assert!(!is_there(&mut stage, "look-shuffle"), "an image has no shapes to shuffle");
    stage.click("look-emblem-y-more");
    stage.wait(ANSWER);
    assert_eq!(look(&mut stage).emblem_image.map(|image| image.y), Some(1));
    stage.click("look-emblem-remove");
    stage.wait(ANSWER);
    assert_eq!(look(&mut stage).emblem_image, None);
    assert!(is_there(&mut stage, "look-shuffle"));
}
