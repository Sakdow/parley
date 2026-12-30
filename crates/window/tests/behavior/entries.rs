//! What the user changes in the tree of the files: a new file, a new folder, a new name, the trash.

use crate::common::*;
use protocol::{Query, Reply};
use stage::Stage;
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::prelude::*;
use window::{
    client::Ask as _,
    go::{Go, Target},
};

const REPO: &str = "repo_nodes";
const LOAD: Duration = Duration::from_millis(400);

fn tree() -> Stage {
    let mut stage = open("code-files");
    stage.wait(LOAD);
    stage
}

fn row(stage: &mut Stage, path: &str) -> Option<usize> {
    (0..80_usize).find(|index| stage.find(("node", *index)).is_some_and(|node| node.label() == Some(path)))
}

/// Puts the cursor of the tree on an entry. The menu gives the keyboard back to the tree.
fn pick(stage: &mut Stage, path: &str) {
    let at = row(stage, path).unwrap_or_else(|| panic!("{path} is not in the tree"));
    stage.right_click(("node", at));
    stage.press("escape");
}

/// The text of a file on the disk. `None` if there is no file.
fn disk(stage: &mut Stage, path: &str) -> Option<String> {
    let found = Rc::new(RefCell::new(None));
    let (slot, path) = (found.clone(), path.to_string());
    stage.update(|cx| {
        let answer = cx.ask(Query::File { repo: REPO.into(), path, rev: None });
        cx.spawn(async move |_| *slot.borrow_mut() = Some(answer.await)).detach();
    });
    stage.wait(ANSWER);
    match found.take() {
        Some(Ok(Reply::File(file))) => Some(file.text),
        _ => None,
    }
}

fn name(stage: &mut Stage, text: &str) {
    stage.press("ctrl-a");
    stage.write(text);
    stage.press("enter");
    stage.wait(LOAD);
}

fn header(stage: &mut Stage) -> String {
    label(stage, "path").split(". ").next().unwrap_or_default().to_string()
}

#[test]
fn a_new_file_opens_ready_for_the_first_letter() {
    let mut stage = tree();
    pick(&mut stage, "credentials");
    stage.press("alt-n");
    assert!(label(&mut stage, "entry-note").contains("in credentials"));
    name(&mut stage, "token.ts");
    assert_eq!(header(&mut stage), "credentials/token.ts");
    assert_eq!(disk(&mut stage, "credentials/token.ts").as_deref(), Some(""));
    stage.write("export");
    stage.press("ctrl-s");
    stage.wait(LOAD);
    assert!(disk(&mut stage, "credentials/token.ts").unwrap().starts_with("export"));
    assert!(row(&mut stage, "credentials/token.ts").is_some());
}

#[test]
fn a_new_folder_is_in_the_tree_under_the_cursor() {
    let mut stage = tree();
    pick(&mut stage, "search/db.ts");
    stage.press("alt-shift-n");
    assert!(label(&mut stage, "entry-note").contains("in search"), "a file gives its folder");
    name(&mut stage, "cache/hot");
    assert!(row(&mut stage, "search/cache").is_some() && row(&mut stage, "search/cache/hot").is_some());
    assert!(!is_there(&mut stage, "entry-name"));
}

#[test]
fn a_wrong_name_keeps_the_field_and_says_why() {
    let mut stage = tree();
    pick(&mut stage, "search/db.ts");
    let before = disk(&mut stage, "search/db.ts");
    stage.press("alt-n");
    for (text, why) in [("", "required"), ("../a.ts", "Invalid"), ("ingest.ts", "taken")] {
        name(&mut stage, text);
        assert!(label(&mut stage, "entry-note").contains(why), "{text}: {}", label(&mut stage, "entry-note"));
    }
    stage.write("b");
    assert!(label(&mut stage, "entry-note").starts_with("New"), "a letter takes the error away");
    stage.press("escape");
    assert!(!is_there(&mut stage, "entry-name"));
    assert_eq!(disk(&mut stage, "search/db.ts"), before);
}

#[test]
fn a_new_name_keeps_the_open_file_and_its_text() {
    let mut stage = tree();
    dispatch(&mut stage, Go(Target::File { repo: REPO.into(), path: "search/ingest.ts".into(), line: None }));
    stage.wait(LOAD);
    stage.write("// mine ");
    assert!(is_there(&mut stage, "save"));

    let at = row(&mut stage, "search").unwrap();
    stage.right_click(("node", at));
    stage.press("up");
    stage.press("up");
    stage.press("enter");
    assert!(is_there(&mut stage, "entry-name"), "the menu has the new name before the trash");
    name(&mut stage, "find");
    assert_eq!(header(&mut stage), "find/ingest.ts");
    assert!(is_there(&mut stage, "save"), "the text that is not saved goes with its file");
    assert!(row(&mut stage, "find/db.ts").is_some(), "an open folder stays open");
    assert!(disk(&mut stage, "search/ingest.ts").is_none());

    dispatch(&mut stage, Go(Target::File { repo: REPO.into(), path: "find/ingest.ts".into(), line: None }));
    stage.press("ctrl-s");
    stage.wait(LOAD);
    assert!(disk(&mut stage, "find/ingest.ts").unwrap().starts_with("// mine "));
}

#[test]
fn the_trash_takes_the_entry_of_the_cursor() {
    let mut stage = tree();
    pick(&mut stage, "search/operations.ts");
    stage.press("delete");
    stage.wait(LOAD);
    assert!(label(&mut stage, "entry-notice").contains("operations.ts"));
    assert!(row(&mut stage, "search/operations.ts").is_none());
    assert!(disk(&mut stage, "search/operations.ts").is_none());
    stage.wait(Duration::from_secs(7));
    assert!(!is_there(&mut stage, "entry-notice"));
}

#[test]
fn the_notice_of_the_trash_takes_the_file_back() {
    let mut stage = tree();
    let before = disk(&mut stage, "search/operations.ts");
    pick(&mut stage, "search/operations.ts");
    stage.press("delete");
    stage.wait(LOAD);
    stage.click("entry-undo");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "entry-notice"));
    assert!(row(&mut stage, "search/operations.ts").is_some());
    assert_eq!(disk(&mut stage, "search/operations.ts"), before);
}

#[test]
fn the_keys_of_the_tree_leave_the_filter_alone() {
    let mut stage = tree();
    pick(&mut stage, "search/operations.ts");
    stage.write("page");
    stage.press("home");
    stage.press("delete");
    stage.wait(LOAD);
    assert!(disk(&mut stage, "search/operations.ts").is_some());
    assert!(is_there(&mut stage, ("found", 0usize)), "the key removed a letter");
}

#[test]
fn the_repository_itself_has_no_new_name_and_no_trash() {
    let mut stage = tree();
    stage.right_click(("node", 0usize));
    stage.press("escape");
    stage.press("f2");
    assert!(!is_there(&mut stage, "entry-name"));
    stage.press("delete");
    stage.wait(LOAD);
    assert!(!is_there(&mut stage, "entry-notice"));
    assert!(is_there(&mut stage, ("node", 0usize)));
}

#[test]
fn escape_closes_the_menu_and_gives_the_keyboard_back() {
    let mut stage = tree();
    pick(&mut stage, "search");
    stage.press("shift-f10");
    assert!(is_there(&mut stage, ElementId::NamedInteger("file-menu".into(), 0)));
    stage.press("escape");
    assert!(!is_there(&mut stage, ElementId::NamedInteger("file-menu".into(), 0)));
    stage.press("f2");
    assert!(is_there(&mut stage, "entry-name"), "the cursor of the tree did not move");
}
