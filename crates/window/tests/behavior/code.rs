//! The code panel: the tree, the editor, its language services, and what happens when a file changes twice.

use crate::{
    common::*,
    engine::{Does, Engine},
};
use demo::Demo;
use gpui_kit::{
    MouseMoveEvent, PlatformInput,
    test::{ClickOptions, TestWindowExt as _},
};
use protocol::{Command, Query, Reply, Settings, TestState, wire::ToEngine};
use stage::Stage;
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::prelude::*;
use window::{
    Page,
    client::Ask as _,
    go::{Go, Target},
};

const REPO: &str = "repo_nodes";
const LOAD: Duration = Duration::from_millis(400);

fn disk(stage: &mut Stage, path: &str) -> String {
    let found = Rc::new(RefCell::new(None));
    let (slot, path) = (found.clone(), path.to_string());
    stage.update(|cx| {
        let answer = cx.ask(Query::File { repo: REPO.into(), path, rev: None });
        cx.spawn(async move |_| *slot.borrow_mut() = Some(answer.await)).detach();
    });
    stage.wait(ANSWER);
    match found.take() {
        Some(Ok(Reply::File(file))) => file.text,
        other => panic!("the file does not open: {other:?}"),
    }
}

/// The whole text of the editor that has the keyboard.
fn editor(stage: &mut Stage) -> String {
    stage.press("ctrl-a");
    stage.press("ctrl-c");
    clipboard(stage)
}

fn line(text: &str, number: usize) -> &str {
    text.lines().nth(number - 1).unwrap_or_default()
}

fn go(stage: &mut Stage, path: &str, line: Option<u32>) {
    let file = Target::File { repo: REPO.into(), path: path.into(), line };
    stage.in_window(|window, cx| window.dispatch_action(Box::new(Go(file)), cx));
    stage.wait(LOAD);
}

fn path(stage: &mut Stage) -> String {
    label(stage, "path").split(". ").next().unwrap_or_default().to_string()
}

/// The row of a file or of a folder in the tree.
fn node(stage: &mut Stage, path: &str) -> ElementId {
    let found = (0..80_usize).find(|index| stage.find(("node", *index)).is_some_and(|node| node.label() == Some(path)));
    ("node", found.unwrap_or_else(|| panic!("{path} is not in the tree"))).into()
}

fn right(stage: &mut Stage, count: usize) {
    for _ in 0..count {
        stage.press("right");
    }
}

/// From the corner of the editor to the middle of a letter. The text did not scroll.
fn letter(line: f32, column: f32) -> Point<Pixels> {
    point(px(48. + 7.5 * (column - 0.5)), px(20. * (line - 0.5)))
}

#[test]
fn a_click_in_the_tree_opens_a_file_and_a_folder() {
    let mut stage = open("code-files");
    assert!(!is_there(&mut stage, "path"), "the panel starts with the changes of the thread");
    assert!(label(&mut stage, ("change", 0usize)).starts_with("search/db.ts"));

    let file = node(&mut stage, "search/ingest.ts");
    stage.click(file);
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/ingest.ts");

    let folder = node(&mut stage, "credentials");
    assert_eq!(stage.find(folder.clone()).unwrap().expanded(), Some(false));
    stage.click(folder.clone());
    stage.wait(LOAD);
    assert_eq!(stage.find(folder).unwrap().expanded(), Some(true));
    assert!(label(&mut stage, ("node", 2usize)).starts_with("credentials/"), "the folder shows its files");
}

#[test]
fn the_changes_go_from_all_that_the_thread_changed_to_what_is_not_committed() {
    let mut stage = open("code-files");
    let rows = |stage: &mut Stage| -> Vec<String> {
        (0..6_usize).filter_map(|index| stage.find(("change", index))?.label().map(str::to_string)).collect()
    };
    let all = rows(&mut stage);
    assert_eq!(all.len(), 4, "{all:?}");
    assert!(all[3].starts_with("search/db.test.ts") && all[3].ends_with("changed by Claude"), "{all:?}");
    assert_eq!(label(&mut stage, "changed-file-place"), "1 of 4", "the pager counts the same files");

    stage.click(ElementId::NamedInteger("changes-since".into(), 0));
    stage.wait(LOAD);
    let now = rows(&mut stage);
    assert_eq!(now.len(), 3, "{now:?}");
    assert!(now[0].starts_with("search/db.ts") && now[0].ends_with("changed by Claude"), "{now:?}");
    assert!(!now[2].contains("Claude"), "the user changed the last file: {now:?}");
    assert_eq!(label(&mut stage, "changed-file-place"), "1 of 3");

    stage.click("toggle-files");
    stage.click("whole-change");
    stage.wait(LOAD);
    assert_eq!(label(&mut stage, "changed-file-place"), "1 of 4", "one click gives the whole change back");
    assert!(!is_there(&mut stage, "whole-change"));
}

#[test]
fn one_changed_file_shows_and_its_menu_opens_the_others() {
    let mut stage = open("code");
    assert!(!is_there(&mut stage, "explorer"), "the tree waits for the user");
    let shown = |stage: &mut Stage| label(stage, "change-name").split(". ").next().unwrap_or_default().to_string();
    assert_eq!(shown(&mut stage), "search/db.ts");
    stage.press("f7");
    stage.wait(LOAD);
    assert_eq!(shown(&mut stage), "search/page.ts");

    stage.click("change-name");
    let test = item(&mut stage, "changed-files", "db.test.ts");
    stage.click(test);
    stage.wait(LOAD);
    assert_eq!(shown(&mut stage), "search/db.test.ts");
    assert!(!is_there(&mut stage, ElementId::NamedInteger("changed-files".into(), 0)), "a choice closes the menu");
    stage.press("alt-left");
    stage.wait(LOAD);
    assert_eq!(shown(&mut stage), "search/page.ts", "the way back knows the file");

    stage.click("change-name");
    stage.press("escape");
    assert!(!is_there(&mut stage, ElementId::NamedInteger("changed-files".into(), 0)));
    stage.click("change-name");
    let whole = item(&mut stage, "changed-files", "Open the file");
    stage.click(whole);
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/page.ts");
    stage.click("path");
    let see = item(&mut stage, "recent", "See the change");
    stage.click(see);
    stage.wait(LOAD);
    assert_eq!(shown(&mut stage), "search/page.ts");
}

#[test]
fn the_keyboard_filters_the_tree_and_opens_the_best_file() {
    let mut stage = open("code-files");
    let folder = node(&mut stage, "credentials");
    stage.click(folder);
    stage.write("operations");
    stage.wait(LOAD);
    assert!(label(&mut stage, ("found", 0usize)).contains("operations"));
    stage.press("enter");
    stage.wait(LOAD);
    assert!(path(&mut stage).contains("operations"));
}

#[test]
fn a_save_writes_the_disk() {
    let mut stage = open("file");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "save"));
    stage.write("// mine ");
    assert!(is_there(&mut stage, "save"), "the header says that the file is not saved");
    assert!(!disk(&mut stage, "search/db.ts").contains("// mine"));

    stage.press("ctrl-s");
    stage.wait(LOAD);
    assert_eq!(line(&disk(&mut stage, "search/db.ts"), 133), "// mine     out.set(id, rebuildPage(texts));");
    assert!(!is_there(&mut stage, "save"));
}

#[test]
fn an_undo_gives_back_the_saved_text() {
    let mut stage = open("file");
    stage.wait(LOAD);
    stage.write("a");
    assert!(is_there(&mut stage, "save"));
    stage.press("ctrl-z");
    assert!(!is_there(&mut stage, "save"), "the text is the one of the disk again");
}

#[test]
fn a_text_that_is_not_saved_waits_for_the_user() {
    let mut stage = open("file");
    stage.wait(LOAD);
    stage.write("// mine ");
    go(&mut stage, "search/page.ts", None);
    assert_eq!(path(&mut stage), "search/page.ts");
    assert!(!is_there(&mut stage, "save"));

    stage.press("alt-left");
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/db.ts");
    assert!(is_there(&mut stage, "save"));
    assert!(line(&editor(&mut stage), 133).starts_with("// mine"));
}

#[test]
fn two_writers_never_lose_a_text() {
    let mut stage = open("file-changed");
    assert!(is_there(&mut stage, "conflict"));
    go(&mut stage, "search/db.ts", None);
    stage.press("ctrl-s");
    stage.wait(LOAD);
    let text = disk(&mut stage, "search/db.ts");
    assert!(text.contains("// theirs") && !text.contains("// mine"), "Ctrl S does not write over the other text");

    stage.click("overwrite");
    stage.wait(LOAD);
    let text = disk(&mut stage, "search/db.ts");
    assert!(text.contains("// mine") && !text.contains("// theirs"));
    assert!(!is_there(&mut stage, "conflict") && !is_there(&mut stage, "save"));
}

#[test]
fn the_user_can_take_the_text_of_the_disk() {
    let mut stage = open("file-changed");
    stage.click("reload");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "conflict") && !is_there(&mut stage, "save"));
    go(&mut stage, "search/db.ts", None);
    let text = editor(&mut stage);
    assert!(text.contains("// theirs") && !text.contains("// mine"));
}

#[test]
fn a_file_that_nobody_writes_follows_the_disk() {
    let mut stage = open("file");
    stage.wait(LOAD);
    window::screens::write_elsewhere(&mut stage, "search/db.ts", "// theirs");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "conflict"));
    go(&mut stage, "search/db.ts", None);
    assert!(editor(&mut stage).ends_with("// theirs\n"));
}

#[test]
fn a_definition_opens_then_the_user_goes_back() {
    let mut stage = open("file");
    stage.wait(LOAD);
    right(&mut stage, 17);
    stage.press("f12");
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/page.ts");
    stage.press("alt-left");
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/db.ts");
    stage.write("// here ");
    let text = editor(&mut stage);
    assert_eq!(
        line(&text, 133),
        "    out.set(id, r// here ebuildPage(texts));",
        "the cursor is where the user left it"
    );
}

#[test]
fn the_references_have_the_keyboard() {
    let mut stage = open("file");
    stage.wait(LOAD);
    right(&mut stage, 17);
    stage.press("shift-f12");
    stage.wait(LOAD);
    let first = label(&mut stage, ("place", 0usize));
    let second = label(&mut stage, ("place", 1usize));
    assert_ne!(first, second);
    stage.press("down");
    stage.press("enter");
    stage.wait(LOAD);
    assert!([first, second].iter().any(|place| place.starts_with(&path(&mut stage))));
}

#[test]
fn the_card_gives_the_signature_and_its_actions() {
    let mut stage = open("file");
    stage.wait(LOAD);
    right(&mut stage, 17);
    stage.press("alt-f12");
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "card"));
    stage.press("escape");
    assert!(!is_there(&mut stage, "card"));
    stage.press("alt-f12");
    stage.wait(LOAD);
    stage.click("definition");
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/page.ts");
}

#[test]
fn the_pointer_shows_the_card_and_ctrl_click_opens_the_definition() {
    let mut stage = open("code");
    go(&mut stage, "search/db.ts", None);
    let at = letter(5., 12.);
    let corner = stage.find("editor").unwrap().bounds().origin;
    stage.in_window(|window, cx| {
        let position = corner + at;
        window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, ..Default::default() }), cx);
    });
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "card"));

    stage.in_window(|window, cx| {
        let ctrl = ClickOptions::new().with_offset(at).with_modifiers(Modifiers::secondary_key(cx));
        window.click_with_options("editor", ctrl, cx);
    });
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/page.ts");
}

#[test]
fn a_completion_replaces_the_word() {
    for key in ["enter", "tab"] {
        let mut stage = open("file-complete");
        stage.press(key);
        stage.wait(LOAD);
        let text = editor(&mut stage);
        let found = line(&text, 134);
        assert!(found.starts_with("re") && !found.starts_with("rere") && found.len() > 8, "{key}: {found}");
    }
}

#[test]
fn a_save_formats_the_text_if_the_user_wants_it() {
    for format_on_save in [false, true] {
        let mut stage = open("file");
        let settings = Settings { format_on_save, ..replica(&mut stage, |replica| replica.settings.clone()) };
        command(&mut stage, Command::UpdateSettings(settings.into()));
        stage.wait(LOAD);
        stage.press("end");
        stage.write("   ");
        stage.press("ctrl-s");
        stage.wait(LOAD);
        stage.wait(LOAD);
        let text = disk(&mut stage, "search/db.ts");
        assert_eq!(line(&text, 133).ends_with("   "), !format_on_save);
        assert!(!is_there(&mut stage, "save"));
    }
}

#[test]
fn a_new_name_that_the_engine_refuses_says_why_and_can_go_again() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Thread("th_bug".into()));
    let path = "search/db.ts".to_string();
    dispatch(&mut stage, Go(Target::File { repo: REPO.into(), path, line: Some(133) }));
    (0..3).for_each(|_| stage.wait(LOAD));
    right(&mut stage, 17);
    let rename = |stage: &mut Stage, name: &str| {
        stage.press("ctrl-a");
        stage.write(name);
        stage.press("enter");
        (0..3).for_each(|_| stage.wait(LOAD));
    };
    stage.press("f2");
    engine.on.set(|frame| match frame {
        ToEngine::Query { query: Query::RenameEdits { .. }, .. } => Does::Refuses,
        _ => Does::Answers,
    });
    rename(&mut stage, "joinParts");
    assert_eq!(label(&mut stage, "rename-help"), "The disk is full.");
    engine.on.set(|_| Does::Answers);
    rename(&mut stage, "joinAll");
    assert!(!is_there(&mut stage, "rename-field"));
    assert!(disk(&mut stage, "search/page.ts").contains("joinAll("));
}

#[test]
fn a_new_name_goes_in_all_the_files() {
    let mut stage = open("file-rename");
    assert!(is_there(&mut stage, "rename-field"));
    stage.press("ctrl-a");
    stage.write("joinParts");
    stage.press("enter");
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "rename-field"));
    for path in ["search/db.ts", "search/page.ts"] {
        let text = disk(&mut stage, path);
        assert!(text.contains("joinParts(") && !text.contains("rebuildPage("), "{path}");
    }
}

#[test]
fn the_user_reaches_a_line_by_its_number() {
    let mut stage = open("file");
    stage.wait(LOAD);
    stage.press("ctrl-g");
    stage.write("40");
    stage.press("enter");
    assert!(!is_there(&mut stage, "line-field"));
    stage.write("// here ");
    assert!(line(&editor(&mut stage), 40).starts_with("// here "));

    go(&mut stage, "search/db.ts", Some(12));
    stage.press("ctrl-g");
    stage.write("90");
    stage.press("escape");
    stage.write("// back ");
    assert!(line(&editor(&mut stage), 12).starts_with("// back "), "Escape gives back the place");
}

#[test]
fn a_problem_goes_away_with_its_fix() {
    let mut stage = open("problems");
    assert!(label(&mut stage, ("place", 0usize)).starts_with("search/ingest.ts, line 35"));
    stage.click(("place", 0usize));
    stage.wait(LOAD);
    stage.press("alt-enter");
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "fixes"));
    stage.press("enter");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "fixes"));
    assert!(!editor(&mut stage).contains(": any"));
    stage.press("ctrl-s");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, ("place", 0usize)), "the list is empty after the save");
}

#[test]
fn a_test_runs_from_its_line_and_shows_its_failure() {
    let mut stage = open("file");
    go(&mut stage, "search/db.test.ts", Some(45));
    let state = |stage: &mut Stage| {
        stage.update(|cx| cx.live().tests.get(&(REPO.into(), "search/db.test.ts".into(), 45)).cloned())
    };
    assert_eq!(state(&mut stage), None);
    stage.press("ctrl-shift-t");
    assert!(matches!(state(&mut stage), Some(TestState::Running)));
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(matches!(state(&mut stage), Some(TestState::Failed { .. })));
    assert!(is_there(&mut stage, "failure"));
    stage.press("escape");
    assert!(!is_there(&mut stage, "failure"));
}

#[test]
fn the_program_stops_on_a_breakpoint() {
    let mut stage = open("debug");
    assert!(is_there(&mut stage, ("frame", 0usize)) && is_there(&mut stage, ("variable", 0usize)));
    let before = label(&mut stage, ("frame", 0usize));
    go(&mut stage, "search/db.ts", None);
    stage.press("f10");
    stage.wait(LOAD);
    assert_ne!(label(&mut stage, ("frame", 0usize)), before, "the program went to the next line");
    stage.press("shift-f5");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, ("frame", 0usize)));
}

#[test]
fn the_chosen_lines_go_to_the_thread() {
    let mut stage = open("file-pick");
    stage.click("ask-lines");
    stage.wait(ANSWER);
    stage.write("Pourquoi ce tri ?");
    stage.press("enter");
    stage.wait(ANSWER);
    let turn = replica(&mut stage, |replica| {
        let turns = &replica.open[&"th_bug".into()].turns;
        turns.values().find(|turn| turn.text.contains("Pourquoi ce tri")).cloned()
    });
    let turn = turn.expect("the message is in the thread");
    assert!(format!("{:?}", turn.attachments).contains("search/db.ts"), "{:?}", turn.attachments);
}

#[test]
fn a_file_that_cannot_open_says_why() {
    for (name, button) in [("binary", "copy-path"), ("huge", "copy-path")] {
        let mut stage = open(name);
        assert!(is_there(&mut stage, button), "{name}");
        assert!(!is_there(&mut stage, "problems"), "{name} has no line for a problem");
    }
    let mut stage = open("file-gone");
    assert!(!is_there(&mut stage, "problems"));
    assert_eq!(path(&mut stage), "search/old.ts");
    assert!(!is_there(&mut stage, "save"));
}

fn chosen(stage: &mut Stage, switch: &'static str) -> Option<String> {
    let mut options = (0..3_usize).filter_map(|index| stage.find((switch, index)));
    let on = options.find(|option| option.selected() == Some(true));
    on.and_then(|option| option.label().map(String::from))
}

#[test]
fn an_image_fits_or_has_its_real_size() {
    let mut stage = open("image");
    assert_eq!(path(&mut stage), "search/pipeline.png");
    assert_eq!(chosen(&mut stage, "zoom").as_deref(), Some("Fit"));
    assert_eq!(chosen(&mut stage, "view"), None, "an image that did not change shows one way");
    stage.click(("zoom", 1_usize));
    assert_eq!(chosen(&mut stage, "zoom").as_deref(), Some("100 %"));
    stage.click("picture");
    assert_eq!(chosen(&mut stage, "zoom").as_deref(), Some("Fit"));
    stage.click("picture");
    assert_eq!(chosen(&mut stage, "zoom").as_deref(), Some("100 %"));
    go(&mut stage, "search/db.ts", None);
    assert!(!is_there(&mut stage, "picture") && chosen(&mut stage, "zoom").is_none());
}

#[test]
fn a_drawing_shows_first_and_a_line_opens_its_text() {
    let mut stage = open("svg");
    assert_eq!(chosen(&mut stage, "view").as_deref(), Some("Preview"));
    assert!(is_there(&mut stage, "picture") && !is_there(&mut stage, "editor"));
    assert_eq!(chosen(&mut stage, "zoom"), None, "the drawing is smaller than its place");
    stage.click(("view", 1_usize));
    assert!(is_there(&mut stage, "editor") && !is_there(&mut stage, "picture"));
    assert!(editor(&mut stage).starts_with("<svg"), "the keyboard goes to the text");
    stage.click(("view", 0_usize));
    go(&mut stage, "search/db.ts", Some(12));
    go(&mut stage, "search/flow.svg", None);
    assert_eq!(chosen(&mut stage, "view").as_deref(), Some("Preview"), "the way stays");
    go(&mut stage, "search/db.ts", Some(12));
    dispatch(&mut stage, window::go::Back);
    assert_eq!(chosen(&mut stage, "view").as_deref(), Some("Preview"), "the way back brings the same page");
    stage.press("ctrl-g");
    assert_eq!(chosen(&mut stage, "view").as_deref(), Some("Source"), "a line is in the text");
    assert!(is_there(&mut stage, "line-field"));
    let mut stage = open("svg-source");
    assert_eq!(chosen(&mut stage, "view").as_deref(), Some("Source"));
}

#[test]
fn a_drawing_follows_its_text() {
    let mut stage = open("svg-source");
    assert!(editor(&mut stage).starts_with("<svg"));
    stage.write("not a drawing");
    stage.click(("view", 0_usize));
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "copy-path"), "the preview shows the text that is not saved");
    assert!(is_there(&mut stage, "save"));
    stage.click(("view", 1_usize));
    stage.press("ctrl-a");
    let text = disk(&mut stage, "search/flow.svg");
    stage.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
    stage.press("ctrl-v");
    stage.click(("view", 0_usize));
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "picture") && !is_there(&mut stage, "copy-path"));
    window::screens::write_elsewhere(&mut stage, "search/flow.svg", "</broken>");
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "copy-path"), "the drawing changes with the file on the disk");
}

#[test]
fn a_broken_image_says_it_and_gives_its_path() {
    let mut stage = open("image-broken");
    assert!(!is_there(&mut stage, "picture") && chosen(&mut stage, "zoom").is_none());
    stage.click("copy-path");
    assert_eq!(clipboard(&mut stage), "search/broken.png");
}
