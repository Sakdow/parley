//! The settings: each change goes to the engine at once, and a value that is wrong never does.

use crate::common::*;
use protocol::{Settings, ThemeChoice};
use stage::Stage;
use window::{
    go::{FindAll, NewThread},
    keys,
};

fn settings(stage: &mut Stage) -> Settings {
    replica(stage, |replica| replica.settings.clone())
}

#[test]
fn a_switch_changes_the_setting() {
    let mut stage = open("settings");
    let before = settings(&mut stage);
    stage.click("remarks");
    stage.wait(ANSWER);
    let after = settings(&mut stage);
    assert_ne!(after.notify.remarks, before.notify.remarks);
    assert_eq!(stage.find("remarks").unwrap().checked(), Some(after.notify.remarks));
    stage.press("space");
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage), before, "the keyboard changes it too");
}

#[test]
fn the_look_changes_in_the_window() {
    let mut stage = open("settings-appearance");
    let dark = stage.image().unwrap();
    stage.click(("theme", 1usize));
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).theme, ThemeChoice::Light);
    let light = stage.image().unwrap();
    assert!(light.get_pixel(700, 60)[0] > dark.get_pixel(700, 60)[0], "the page is light");
    stage.click(("text-size", 3usize));
    stage.wait(ANSWER);
    assert!(settings(&mut stage).text_size > 1.);
}

#[test]
fn a_token_leaves_the_page_after_the_save() {
    let mut stage = open("settings-token");
    stage.write("secret-of-the-forge");
    stage.click("save-token");
    stage.wait(EFFECT);
    assert!(settings(&mut stage).forge.has_token);
    assert!(is_there(&mut stage, "token") && !is_there(&mut stage, "save-token"), "the field is closed");
    let all = serde_json::to_string(&settings(&mut stage)).unwrap();
    assert!(!all.contains("secret-of-the-forge"));

    stage.click("token");
    stage.click("remove-token");
    stage.wait(EFFECT);
    assert!(!settings(&mut stage).forge.has_token);
}

#[test]
fn a_workspace_goes_away_after_a_second_click() {
    let mut stage = open("settings-workspaces");
    let count = |stage: &mut Stage| replica(stage, |replica| replica.workspaces.len());
    let before = count(&mut stage);
    stage.click("keep");
    assert!(!is_there(&mut stage, "remove-now"));
    assert_eq!(count(&mut stage), before);
    stage.click(("remove", 0usize));
    stage.click("remove-now");
    stage.wait(ANSWER);
    assert_eq!(count(&mut stage), before - 1);
}

#[test]
fn the_index_goes_to_a_part() {
    let mut stage = open("settings");
    assert!(!stage.find("maintain").is_some_and(|switch| switch.visible()));
    stage.click(("part", 6usize));
    stage.wait(ANSWER);
    assert!(stage.find("maintain").is_some_and(|switch| switch.visible()));
    assert_eq!(stage.find(("part", 6usize)).unwrap().selected(), Some(true));
}

#[test]
fn the_memory_names_each_program_of_the_app() {
    let mut stage = open("settings-memory");
    stage.wait(ANSWER);
    let line =
        |stage: &mut Stage, at: usize| stage.find(("memory-line", at)).and_then(|line| line.label().map(str::to_owned));
    let names: Vec<String> = (0..3).filter_map(|at| line(&mut stage, at)).collect();
    assert_eq!(names, ["Windows", "Engine", "Claude · Support bot, truncated pages"]);
    let first = stage.find(("memory-line", 0usize)).unwrap();
    assert!(first.visible(), "the part comes back to the screen when its numbers come");
}

#[test]
fn a_shortcut_of_the_user_replaces_the_default() {
    let mut stage = open("settings");
    let opens = |stage: &mut Stage, key: &str| {
        stage.press(key);
        stage.wait(ANSWER);
        let open = is_there(stage, "palette");
        stage.press("escape");
        stage.wait(ANSWER);
        open
    };
    assert!(opens(&mut stage, "ctrl-k") && !opens(&mut stage, "ctrl-u"));
    let chosen = [("search.all", "ctrl-u"), ("thread.new", "")].map(|(id, keys)| (id.to_string(), keys.to_string()));
    stage.update(|cx| keys::apply(&chosen.into(), cx));
    assert!(opens(&mut stage, "ctrl-u") && !opens(&mut stage, "ctrl-k"));
    let shown = stage.update(|cx| (keys::of::<FindAll>(cx), keys::of::<NewThread>(cx)));
    assert_eq!(shown, ("Ctrl U".into(), "".into()));
    stage.update(keys::bind);
    assert!(opens(&mut stage, "ctrl-k") && !opens(&mut stage, "ctrl-u"), "the default is back");
}

#[test]
fn check_now_asks_the_engine_and_says_that_the_app_is_up_to_date() {
    let mut stage = open("settings-about");
    assert!(stage.find("update-latest").is_none());
    stage.click("update-check");
    stage.wait(ANSWER);
    assert!(stage.find("update-latest").is_some(), "the engine found no newer version");
}

fn look(stage: &mut Stage) -> protocol::WorkspaceLook {
    replica(stage, |replica| replica.workspaces[&"ws_perso".into()].look.clone())
}

#[test]
fn the_look_of_a_workspace_changes_from_its_line() {
    let mut stage = open("settings-workspace-look");
    assert!(is_there(&mut stage, "look-band"), "the band shows as in the sidebar");
    stage.click(("look-hue", 2usize));
    stage.wait(ANSWER);
    assert_eq!(look(&mut stage).hue, Some(2));
    stage.click(("look-art", 3usize));
    stage.click("look-shuffle");
    stage.click("look-top-line");
    stage.wait(ANSWER);
    let changed = look(&mut stage);
    assert_eq!((changed.art, changed.emblem, changed.top_line), (Some(protocol::Art::Dots), 1, false));
    stage.click("look-hue-auto");
    stage.click("look-reset");
    stage.wait(ANSWER);
    assert_eq!((look(&mut stage).hue, look(&mut stage).emblem), (None, 0), "the name gives them again");
}

#[test]
fn the_models_come_from_claude_code_and_the_older_ones_stand_last() {
    let mut stage = open("settings-claude");
    stage.click("model");
    let labels: Vec<String> =
        (0..10_usize).filter_map(|at| stage.find(("models", at))?.label().map(str::to_string)).collect();
    let newest = ["Default model", "Opus 5.6", "Opus 5.5", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5"];
    assert_eq!(labels, [&newest[..], &["Fable 5.1", "Opus 4.8"]].concat());
    stage.click(("models", 3_usize));
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).claude.model.as_deref(), Some("fable"), "an alias follows the newest version");
}
