//! The settings: each change goes to the engine at once, and a value that is wrong never does.

use crate::common::*;
use protocol::{Command, Settings, ThemeChoice};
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
fn a_short_delay_of_the_file_is_not_none() {
    let mut stage = open("settings-reviews");
    let mut written = settings(&mut stage);
    written.review.hold_secs = 1;
    command(&mut stage, Command::UpdateSettings(written.into()));
    let shown = label(&mut stage, "hold");
    assert!(shown.contains("5 seconds"), "{shown}");
}

#[test]
fn the_look_changes_in_the_window() {
    let mut stage = open("settings-appearance");
    let dark = stage.image().unwrap();
    stage.click("theme");
    stage.click(("theme-menu", 1usize));
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).theme, ThemeChoice::Light);
    let light = stage.image().unwrap();
    assert!(!is_there(&mut stage, ("theme-menu", 1usize)), "the menu closes after the choice");
    assert!(light.get_pixel(700, 60)[0] > dark.get_pixel(700, 60)[0], "the page is light");
    stage.click("text-size");
    stage.press("escape");
    assert!(!is_there(&mut stage, ("text-size-menu", 0usize)), "Escape closes the menu");
    stage.click("text-size");
    stage.press("end");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(settings(&mut stage).text_size > 1.1, "the keyboard picks the last size");
}

#[test]
fn a_repo_that_the_user_hides_leaves_the_list_of_the_reviews() {
    let mut stage = open("settings-reviews");
    assert!(settings(&mut stage).forge.muted.is_empty());
    stage.click("hidden");
    let slug = label(&mut stage, ("hidden-menu", 0usize));
    stage.click(("hidden-menu", 0usize));
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).forge.muted, [slug.as_str()]);
    stage.click("hidden");
    stage.click(("hidden-menu", 0usize));
    stage.wait(ANSWER);
    assert!(settings(&mut stage).forge.muted.is_empty(), "the same choice shows it again");
}

#[test]
fn the_steps_of_a_new_ticket_are_a_choice() {
    let mut stage = open("settings-steps");
    let before = settings(&mut stage).crew.first_list().id;
    stage.click("first-list");
    let other = replica(&mut stage, |replica| replica.settings.crew.lists().into_iter().find(|one| one.id != before));
    let other = item(&mut stage, "first-list-menu", &other.unwrap().name);
    stage.click(other);
    stage.wait(ANSWER);
    assert_ne!(settings(&mut stage).crew.first_list().id, before);
    stage.click("see-profiles");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "first-list"), "the page of the agents opens");
}

#[test]
fn a_profile_that_a_repo_shares_joins_the_ones_of_the_user() {
    let mut stage = open("settings-steps");
    let added = |stage: &mut Stage| settings(stage).crew.profile("nodes-migrations").is_some();
    assert!(!is_there(&mut stage, ("add-shared", 0usize)), "the page looks only on request");
    stage.click("look-profiles");
    stage.wait(ANSWER);
    assert!(!added(&mut stage));
    stage.click(("add-shared", 0usize));
    stage.wait(ANSWER);
    assert!(added(&mut stage));
    stage.click(("open-shared", 0usize));
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "look-profiles"), "the page of the profile opens");
}

#[test]
fn a_repo_that_leaves_the_workspace_comes_back() {
    let mut stage = open("settings-workspaces");
    let repos = |stage: &mut Stage| replica(stage, |replica| replica.last_workspace().unwrap().repos.clone());
    let before = repos(&mut stage);
    stage.click(("remove-repo", 0usize));
    stage.wait(ANSWER);
    assert_eq!(repos(&mut stage), before[1..]);
    let undo = act(&mut stage).expect("the message has a button");
    stage.click(undo);
    stage.wait(EFFECT);
    assert_eq!(repos(&mut stage).len(), before.len());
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
    stage.click("remove");
    stage.click("remove-now");
    stage.wait(ANSWER);
    assert_eq!(count(&mut stage), before - 1);
}

#[test]
fn the_index_goes_to_a_part() {
    let mut stage = open("settings");
    assert!(!is_there(&mut stage, "maintain"));
    stage.click(("part", 8usize));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "maintain") && !is_there(&mut stage, "remarks"), "one section at a time");
    assert_eq!(stage.find(("part", 8usize)).unwrap().selected(), Some(true));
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

#[test]
fn the_experimental_versions_are_a_choice_that_the_app_follows_at_once() {
    let mut stage = open("settings-about");
    let is_on = |stage: &mut Stage| settings(stage).update.experimental;
    assert!(!is_on(&mut stage), "nobody gets them without a choice");
    stage.click("experimental");
    stage.wait(ANSWER);
    stage.wait(ANSWER);
    assert!(is_on(&mut stage));
    assert!(stage.find("update-latest").is_some(), "the engine looked for one");
    stage.click("experimental");
    stage.wait(ANSWER);
    assert!(!is_on(&mut stage));
    assert!(open("settings-about-dev").find("experimental").is_none(), "a local build has no updates");
}

fn look(stage: &mut Stage) -> protocol::WorkspaceLook {
    replica(stage, |replica| replica.last_workspace().expect("a workspace").look.clone())
}

#[test]
fn the_look_of_a_workspace_changes_from_its_line() {
    let mut stage = open("settings-workspace-look");
    assert!(is_there(&mut stage, "look-band"), "the band shows as in the sidebar");
    let middle = |stage: &mut Stage, id: ui::prelude::ElementId| stage.find(id).unwrap().bounds().center().y;
    let (image, art) = ("look-band-image".into(), ("look-art", 0usize).into());
    assert_eq!(middle(&mut stage, image), middle(&mut stage, art), "one line for the band");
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
        (0..10_usize).filter_map(|at| stage.find(("model-menu", at))?.label().map(str::to_string)).collect();
    let newest = ["Default model", "Opus 5.6", "Opus 5.5", "Fable 5.2", "Sonnet 5.6", "Haiku 5.5"];
    assert_eq!(labels, [&newest[..], &["Fable 5.1", "Opus 4.8"]].concat());
    stage.click(("model-menu", 3_usize));
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).claude.model.as_deref(), Some("fable"), "an alias follows the newest version");
}
