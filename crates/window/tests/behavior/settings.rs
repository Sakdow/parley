//! The settings: each change goes to the engine at once, and a value that is wrong never does.

use crate::{
    common::*,
    engine::{Does, Engine},
};
use demo::Demo;
use protocol::{Command, Settings, ThemeChoice, wire::ToEngine};
use stage::Stage;
use ui::prelude::*;
use window::{
    Page,
    go::{FindAll, NewThread, Section},
    keys, screens,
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
    let on = |stage: &mut Stage| (0..4usize).find(|at| stage.find(("hold", *at)).unwrap().selected() == Some(true));
    assert_eq!(on(&mut stage), None, "no choice is the one of the file");
    stage.click("short");
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).review.hold_secs, 1, "another setting keeps it");
    stage.click(("hold", 2usize));
    stage.wait(ANSWER);
    assert_eq!((settings(&mut stage).review.hold_secs, on(&mut stage)), (10, Some(2)));
}

#[test]
fn the_look_changes_in_the_window() {
    let mut stage = open("settings-appearance");
    let dark = stage.image().unwrap();
    stage.click(("theme", 1usize));
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).theme, ThemeChoice::Light);
    let light = stage.image().unwrap();
    assert_eq!(stage.find(("theme", 1usize)).unwrap().selected(), Some(true));
    assert!(light.get_pixel(700, 60)[0] > dark.get_pixel(700, 60)[0], "the page is light");
    stage.click(("text-size", 2usize));
    stage.press("tab");
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(settings(&mut stage).text_size > 1.1, "the keyboard picks the last size");
}

#[test]
fn a_menu_of_the_settings_follows_the_keyboard() {
    let mut stage = open("settings-claude");
    stage.click("effort");
    stage.press("escape");
    assert!(!is_there(&mut stage, ("effort-menu", 0usize)), "Escape closes the menu");
    let before = settings(&mut stage).claude;
    stage.click("effort");
    stage.press("end");
    stage.press("enter");
    stage.wait(ANSWER);
    assert_ne!(settings(&mut stage).claude, before, "Enter picks the last one");
}

#[test]
fn the_sample_of_a_setting_follows_it() {
    let mut stage = open("settings-reviews");
    assert!(label(&mut stage, "comment-sample").contains("On peut la sauter"));
    stage.click(("language", 0usize));
    stage.click("conventional");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "comment-sample"), "The last part can be empty. Can we skip it?");

    let mut stage = open("settings-claude");
    let said = |stage: &mut Stage| label(stage, "work-sample");
    let before = stage.find("work-sample").unwrap().bounds().size.height;
    assert_eq!(said(&mut stage), "The work of Claude: Summary");
    stage.click(("detail", 2usize));
    stage.wait(ANSWER);
    assert_eq!(said(&mut stage), "The work of Claude: All. The first 12 lines of 60");
    assert!(stage.find("work-sample").unwrap().bounds().size.height > before * 3., "the lines show");
}

#[test]
fn the_wheel_goes_through_a_sample() {
    let screen = screens::all().into_iter().find(|screen| screen.name == "settings-claude").unwrap();
    let mut stage = screen.open_at(Look::default(), (960., 600.)).unwrap();
    let top = |stage: &mut Stage| stage.find("mode").unwrap().bounds().top();
    let before = top(&mut stage);
    stage.scroll("work-sample", 4.);
    stage.wait(ANSWER);
    assert!(top(&mut stage) < before);
}

#[test]
fn a_notification_shows_under_the_pointer_and_with_the_keyboard() {
    let mut stage = open("settings-notifications");
    stage.in_window(|window, _| window.activate_window());
    assert!(label(&mut stage, "notify-sample").starts_with("New PR to review"));
    stage.hover("messages-ready");
    stage.wait(ANSWER);
    assert!(label(&mut stage, "notify-sample").starts_with("Review ready"));
    stage.click("remarks");
    stage.press("tab");
    stage.wait(ANSWER);
    let shown = label(&mut stage, "notify-sample");
    assert!(shown.starts_with("Question"), "{shown}");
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
    let at =
        |stage: &mut Stage| (0..4usize).find(|at| stage.find(("first-list", *at)).unwrap().selected() == Some(true));
    let other = usize::from(at(&mut stage) == Some(0));
    stage.click(("first-list", other));
    stage.wait(ANSWER);
    assert_eq!(at(&mut stage), Some(other));
    assert_ne!(settings(&mut stage).crew.first_list().id, before);
    stage.click("see-profiles");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "see-profiles"), "the page of the agents opens");
}

#[test]
fn a_new_list_of_steps_opens_its_page() {
    let mut stage = open("settings-steps");
    let lists = |stage: &mut Stage| settings(stage).crew.lists();
    let before = lists(&mut stage);
    stage.click("new-list");
    stage.wait(EFFECT);
    let after = lists(&mut stage);
    assert_eq!(after.len(), before.len() + 1);
    let made = after.iter().find(|list| before.iter().all(|old| old.id != list.id)).unwrap();
    assert!(!is_there(&mut stage, "see-steps"), "the page of the list opens");
    stage.press("alt-left");
    stage.wait(ANSWER);
    let at = (0..8usize).find(|at| stage.find(("first-list", *at)).is_some_and(|row| row.label() == Some(&made.name)));
    let is_first = stage.find(("first-list", at.expect("the new list has a row"))).unwrap().selected();
    assert_eq!(is_first, Some(false), "it does not become the one of the new tickets");
}

fn refuses(frame: &ToEngine) -> Does {
    if matches!(frame, ToEngine::Command { .. }) { Does::Refuses } else { Does::Answers }
}

#[test]
fn a_list_that_the_engine_refuses_can_be_made_again() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Settings(Section::Steps));
    let before = settings(&mut stage).crew.lists().len();
    engine.on.set(refuses);
    stage.click("new-list");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "see-steps"), "the page stays");
    engine.on.set(|_| Does::Waits);
    stage.click("new-list");
    stage.click("new-list");
    stage.wait(ANSWER);
    let sent = engine.heard.borrow().iter().filter(|sent| matches!(sent, Command::UpdateSettings(_))).count();
    assert_eq!(sent, 2, "the second click waits for the answer of the first one");
    assert_eq!(settings(&mut stage).crew.lists().len(), before);
}

#[test]
fn a_setting_that_the_engine_refuses_goes_back() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Settings(Section::Appearance));
    let theme = |stage: &mut Stage| (0..3usize).find(|at| stage.find(("theme", *at)).unwrap().selected() == Some(true));
    let before = theme(&mut stage);
    engine.on.set(refuses);
    stage.click(("theme", 1usize));
    stage.wait(EFFECT);
    assert_eq!(theme(&mut stage), before);
    engine.on.set(|_| Does::Waits);
    stage.click(("theme", 1usize));
    stage.wait(ANSWER);
    assert_eq!(theme(&mut stage), Some(1), "the page does not wait for the engine");
    engine.lose(&mut stage);
    assert_eq!(theme(&mut stage), before, "an engine that stops did not take it");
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
    let mut stage = open("settings-workspaces-end");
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
    stage.click(("part", 10usize));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "maintain") && !is_there(&mut stage, "remarks"), "one section at a time");
    assert_eq!(stage.find(("part", 10usize)).unwrap().selected(), Some(true));
}

fn find(stage: &mut Stage, text: &str) {
    stage.click("settings-find");
    stage.press("ctrl-a");
    stage.write(text);
    stage.wait(ANSWER);
}

/// The pages that the search found, by their place in the list at the left.
fn found(stage: &mut Stage) -> Vec<usize> {
    (0..12usize).filter(|at| is_there(stage, ("found", *at))).collect()
}

#[test]
fn the_search_finds_a_setting_and_changes_it_there() {
    let mut stage = open("settings");
    find(&mut stage, "FONT");
    assert_eq!(found(&mut stage), [0], "a setting has other names");
    assert!(!is_there(&mut stage, "remarks"), "the results take the place of the page");
    assert!((0..12usize).all(|at| stage.find(("part", at)).unwrap().selected() != Some(true)));
    stage.click(("text-size", 0usize));
    stage.wait(ANSWER);
    assert_eq!(settings(&mut stage).text_size, 0.92);
    assert_eq!(found(&mut stage), [0], "the results stay after a change");

    find(&mut stage, "zzzz");
    assert!(found(&mut stage).is_empty() && is_there(&mut stage, "settings-nothing"));

    find(&mut stage, "prompts");
    stage.click(("found", 7usize));
    stage.wait(ANSWER);
    assert_eq!(stage.find(("part", 7usize)).unwrap().selected(), Some(true));
    assert!(is_there(&mut stage, "model") && found(&mut stage).is_empty(), "the name of the page opens it");
}

#[test]
fn enter_opens_the_first_page_and_escape_empties_the_search() {
    let mut stage = open("settings");
    find(&mut stage, "gitea token");
    assert_eq!(found(&mut stage).first(), Some(&5));
    stage.press("enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "token") && found(&mut stage).is_empty());

    find(&mut stage, "contrast");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "token"), "the page of before is back");
    assert_eq!(stage.find(("part", 5usize)).unwrap().selected(), Some(true));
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
fn the_look_of_a_workspace_changes_from_its_page() {
    let mut stage = open("settings-workspaces");
    stage.click(("look-hue", 2usize));
    stage.wait(ANSWER);
    assert_eq!(look(&mut stage).hue, Some(2));
    stage.click(("look-scene", 2usize));
    stage.reach("section", "look-top-line");
    stage.click("look-shuffle");
    stage.click("look-top-line");
    stage.wait(ANSWER);
    let changed = look(&mut stage);
    assert_eq!((changed.scene.as_deref(), changed.emblem, changed.top_line), (Some("jellyfish"), 1, false));
    stage.click("look-reset");
    stage.scroll("section", -60.);
    stage.settle();
    stage.click("look-hue-auto");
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

fn teams(stage: &mut Stage) -> Vec<String> {
    settings(stage).tracker.teams.into_iter().map(|team| team.name).collect()
}

#[test]
fn the_user_says_which_team_is_theirs_and_stops_following_one() {
    let mut stage = open("settings-tickets-teams");
    assert!(!is_there(&mut stage, ("own-team", 0usize)), "the first team is the one of the user");
    stage.click(("own-team", 1usize));
    stage.wait(EFFECT);
    assert_eq!(teams(&mut stage), ["Atlas", "Orbit"]);
    stage.click(("leave-team", 0usize));
    stage.wait(EFFECT);
    assert_eq!(teams(&mut stage), ["Orbit"]);
    let undo = act(&mut stage).expect("the message has Undo");
    stage.click(undo);
    stage.wait(EFFECT);
    assert_eq!(teams(&mut stage), ["Atlas", "Orbit"]);
}

/// A double click. The first press can take the row away, so the second one lands on the next row.
fn twice(stage: &mut Stage, id: impl Into<ElementId>) {
    let place = stage.find(id).expect("the button is there").bounds().center();
    for click_count in [1, 2] {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let down = MouseDownEvent { button, position: place, modifiers, click_count, first_mouse: false };
        stage.in_window(|window, cx| window.dispatch_event(PlatformInput::MouseDown(down), cx));
        let up = MouseUpEvent { button, position: place, modifiers, click_count };
        stage.in_window(|window, cx| window.dispatch_event(PlatformInput::MouseUp(up), cx));
        stage.wait(EFFECT);
    }
}

#[test]
fn a_double_click_stops_one_team() {
    let mut stage = open("settings-tickets-teams");
    let before = teams(&mut stage).len();
    twice(&mut stage, ("leave-team", 0usize));
    assert_eq!(teams(&mut stage).len(), before - 1);
}

#[test]
fn a_double_click_takes_one_repo_and_one_folder_away() {
    let mut stage = open("settings-workspaces");
    let repos = |stage: &mut Stage| replica(stage, |replica| replica.last_workspace().unwrap().repos.len());
    let before = repos(&mut stage);
    stage.reach("section", ("remove-repo", 0usize));
    stage.scroll("section", 8.);
    twice(&mut stage, ("remove-repo", 0usize));
    assert_eq!(repos(&mut stage), before - 1);

    let roots = ["/work/one", "/work/two", "/work/three"].map(std::path::PathBuf::from).to_vec();
    let changed = Settings { roots, ..settings(&mut stage) };
    command(&mut stage, Command::UpdateSettings(changed.into()));
    stage.reach("section", ("root", 0usize));
    stage.scroll("section", 8.);
    twice(&mut stage, ("root", 0usize));
    assert_eq!(settings(&mut stage).roots.len(), 2);
}

#[test]
fn clicks_in_a_row_delete_one_workspace() {
    let mut stage = open("settings-workspaces");
    let known = |stage: &mut Stage| replica(stage, |replica| replica.workspaces.len());
    let before = known(&mut stage);
    stage.reach("section", "remove");
    stage.scroll("section", 60.);
    twice(&mut stage, "remove");
    assert_eq!(known(&mut stage), before, "the second click of a double click does not answer the question");
    twice(&mut stage, "remove-now");
    assert_eq!(known(&mut stage), before - 1);
    assert!(!is_there(&mut stage, "remove-now"), "the next workspace asks first");
    assert!(stage.find(("look-scene", 0usize)).unwrap().visible(), "the page of the next workspace starts at its top");
}

#[test]
fn undo_puts_a_repo_back_in_its_place() {
    let mut stage = open("settings-workspaces");
    let repos = |stage: &mut Stage| replica(stage, |replica| replica.last_workspace().unwrap().repos.clone());
    let before = repos(&mut stage);
    stage.reach("section", ("remove-repo", 0usize));
    stage.scroll("section", 8.);
    stage.click(("remove-repo", 0usize));
    stage.wait(ANSWER);
    assert_eq!(repos(&mut stage), before[1..]);
    let undo = act(&mut stage).expect("the message has Undo");
    stage.click(undo);
    stage.wait(EFFECT);
    assert_eq!(repos(&mut stage), before);
}

#[test]
fn change_in_the_results_opens_the_page_of_the_other_workspace() {
    let mut stage = open("settings-workspaces");
    search(&mut stage, "personal");
    stage.click(("place", 0usize));
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("look-scene", 0usize)));
    assert!(!is_there(&mut stage, ("found", 0usize)));
}

fn search(stage: &mut Stage, text: &str) {
    stage.click("settings-find");
    stage.write(text);
    stage.wait(ANSWER);
}

#[test]
fn escape_closes_a_menu_of_the_results_then_the_results() {
    const CLAUDE: (&str, usize) = ("found", 7);
    let mut stage = open("settings");
    search(&mut stage, "effort");
    stage.click("effort");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("effort-menu", 0usize)));
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("effort-menu", 0usize)));
    assert!(is_there(&mut stage, CLAUDE));
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, CLAUDE));
}

#[test]
fn escape_leaves_the_results_after_a_change_in_them() {
    let mut stage = open("settings");
    search(&mut stage, "contrast");
    stage.click(("contrast", 2usize));
    stage.wait(ANSWER);
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, ("found", 0usize)));
}

#[test]
fn the_sample_of_claude_says_where_an_output_is_cut() {
    let mut stage = open("settings-claude");
    stage.click(("detail", 2usize));
    stage.wait(ANSWER);
    let mut says = Vec::new();
    for at in 0..4usize {
        stage.reach("section", ("output-lines", at));
        stage.click(("output-lines", at));
        stage.wait(ANSWER);
        says.push(label(&mut stage, "work-sample"));
    }
    let wanted = [6, 12, 24, 48].map(|lines| format!("The work of Claude: All. The first {lines} lines of 60"));
    assert_eq!(says, wanted);
}

#[test]
fn a_team_joins_from_the_settings() {
    let mut stage = open("settings-tickets-follow");
    let before = teams(&mut stage).len();
    let name = label(&mut stage, ("board", 0usize));
    stage.click(("board", 0usize));
    stage.wait(EFFECT);
    let now = teams(&mut stage);
    assert_eq!(now.len(), before + 1);
    assert!(name.starts_with(now.last().unwrap().as_str()));
}

#[test]
fn a_status_ends_a_ticket_or_not() {
    let mut stage = open("settings-tickets");
    stage.wait(EFFECT);
    let is_on = |stage: &mut Stage, name: &str| {
        let tracker = settings(stage).tracker;
        let status = replica(stage, |replica| {
            let mut all = replica.tickets.values().map(|ticket| &ticket.status);
            all.find(|status| status.name == name).cloned()
        });
        tracker.is_final(&status.unwrap())
    };
    let chip = |stage: &mut Stage, name: &str| {
        let ids = (0..12usize).map(|at| ElementId::from(("end-status", at)));
        let found = ids.into_iter().find(|id| stage.find(id.clone()).is_some_and(|chip| chip.label() == Some(name)));
        found.unwrap_or_else(|| panic!("no chip {name}"))
    };
    stage.reach("section", ("end-status", 0usize));
    for (name, before) in [("In review", false), ("Done", true)] {
        assert_eq!(is_on(&mut stage, name), before, "{name}");
        for after in [!before, before] {
            let chip = chip(&mut stage, name);
            stage.click(chip);
            stage.wait(EFFECT);
            assert_eq!(is_on(&mut stage, name), after, "{name}");
        }
    }
}
