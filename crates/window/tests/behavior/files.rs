//! The page of the code: the open files, the copy that shows, its change, and the worktrees.

use crate::common::*;
use protocol::{Query, Reply, RepoCopy};
use stage::Stage;
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::prelude::*;
use window::{
    client::Ask as _,
    go::{Go, Target},
};

const LOAD: Duration = Duration::from_millis(400);

fn wait(stage: &mut Stage) {
    (0..4).for_each(|_| stage.wait(LOAD));
}

fn click(stage: &mut Stage, id: impl Into<ElementId>) {
    stage.click(id);
    wait(stage);
}

fn copies(stage: &mut Stage) -> Vec<RepoCopy> {
    let found = Rc::new(RefCell::new(None));
    let slot = found.clone();
    stage.update(|cx| {
        let workspace = cx.replica().last_workspace().expect("a workspace").id.clone();
        let answer = cx.ask(Query::Copies { workspace });
        cx.spawn(async move |_| *slot.borrow_mut() = Some(answer.await)).detach();
    });
    stage.wait(ANSWER);
    match found.take() {
        Some(Ok(Reply::Copies(copies))) => copies,
        other => panic!("the copies do not come: {other:?}"),
    }
}

fn copy_of(stage: &mut Stage, repo: &str) -> RepoCopy {
    copies(stage).into_iter().find(|copy| copy.id == repo.into()).expect("the copy")
}

/// The row of a copy, by its branch.
fn row(stage: &mut Stage, branch: &str) -> usize {
    let found = (0..20_usize)
        .find(|index| stage.find(text(format!("copy-{index}"))).is_some_and(|row| row.label() == Some(branch)));
    found.unwrap_or_else(|| panic!("{branch} is not in the list"))
}

fn is_on(stage: &mut Stage, id: impl Into<ElementId>) -> bool {
    stage.find(id).is_some_and(|tab| tab.selected() == Some(true))
}

#[test]
fn the_page_opens_on_the_first_changed_file_and_keeps_the_others_in_tabs() {
    let mut stage = open("files-first");
    assert_eq!(label(&mut stage, text("file-0")), "db.ts");
    assert!(is_on(&mut stage, text("file-0")) && !is_on(&mut stage, "tab-changes"));
    dispatch(&mut stage, Go(Target::File { repo: "repo_nodes".into(), path: "search/ingest.ts".into(), line: None }));
    wait(&mut stage);
    assert_eq!(label(&mut stage, text("file-1")), "ingest.ts");
    assert!(is_on(&mut stage, text("file-1")));

    click(&mut stage, text("file-1-close"));
    assert!(is_on(&mut stage, text("file-0")), "the last tab takes its place");
    click(&mut stage, text("file-0-close"));
    assert!(is_on(&mut stage, "tab-changes"), "without a file, the change of the copy shows");
}

#[test]
fn the_changes_show_one_file_at_a_time() {
    let mut stage = open("files-change");
    assert!(is_on(&mut stage, "tab-changes"));
    let shown = |stage: &mut Stage| (0..3_usize).find(|index| is_on(stage, ("change", *index)));
    assert_eq!(shown(&mut stage), Some(0));
    assert_eq!(label(&mut stage, "changed-file-place"), "1 of 4");
    assert!(is_there(&mut stage, ("change", 3_usize)) && !is_there(&mut stage, ("change", 4_usize)));
    assert_eq!(copy_of(&mut stage, "repo_nodes").files, 4, "the tab has the number of the copy, then of the list");
    click(&mut stage, "changed-file-next");
    assert_eq!(shown(&mut stage), Some(1), "the list says which file shows");
    click(&mut stage, ("change", 0_usize));
    assert_eq!(shown(&mut stage), Some(0));
    assert!(!is_there(&mut stage, "deliver"), "the main copy ships nothing");
}

#[test]
fn the_picker_changes_the_copy_and_stays_on_the_changes() {
    let mut stage = open("files-change");
    click(&mut stage, "pick-copy");
    let readme = item(&mut stage, "copies-menu", "docs/node-readme");
    click(&mut stage, readme);
    assert!(is_on(&mut stage, "tab-changes"));
    assert!(label(&mut stage, "pick-copy").ends_with("docs/node-readme"));
    assert!(label(&mut stage, ("change", 0_usize)).starts_with("README.md"));
    assert!(is_there(&mut stage, "copy-work"), "the list says whose work this is");
    click(&mut stage, "deliver");
    assert!(is_there(&mut stage, "deliver-sheet"), "the work of the copy ships");
}

#[test]
fn a_link_to_a_file_of_a_worktree_shows_its_copy() {
    let mut stage = open("files-first");
    let repo = protocol::RepoId::from("repo_nodes").in_worktree(&"th_readme".into());
    dispatch(&mut stage, Go(Target::File { repo, path: "README.md".into(), line: None }));
    wait(&mut stage);
    assert!(label(&mut stage, "pick-copy").ends_with("docs/node-readme"));
    click(&mut stage, text("file-0"));
    assert!(label(&mut stage, "pick-copy").ends_with("feat/whole-page"), "a tab goes back to its copy");
}

#[test]
fn the_field_finds_a_file_then_the_lines_of_the_text() {
    let mut stage = open("files-first");
    stage.press("ctrl-p");
    stage.write("ingest.ts");
    wait(&mut stage);
    assert!(label(&mut stage, ("found", 1_usize)).contains("ingest"));
    stage.press("enter");
    wait(&mut stage);
    assert!(is_on(&mut stage, text("file-1")));
    assert_eq!(label(&mut stage, text("file-1")), "ingest.ts");
}

#[test]
fn the_field_finds_the_names_of_the_code() {
    let mut stage = open("files-first");
    stage.press("ctrl-p");
    stage.write("rebuildPage");
    wait(&mut stage);
    assert_eq!(label(&mut stage, ("found", 1_usize)), "rebuildPage, search/page.ts, line 19");
    click(&mut stage, ("found", 1_usize));
    assert_eq!(label(&mut stage, text("file-1")), "page.ts");
}

#[test]
fn the_bar_of_a_file_goes_from_name_to_name() {
    let mut stage = open("files-names");
    let names: Vec<_> = (0..20_u64)
        .filter_map(|index| stage.find(ElementId::NamedInteger("names-menu".into(), index))?.label().map(String::from))
        .collect();
    assert!(names.len() > 1, "{names:?}");
    let last = item(&mut stage, "names-menu", names.last().unwrap());
    click(&mut stage, last);
    assert!(!is_there(&mut stage, ElementId::NamedInteger("names-menu".into(), 0)));
    click(&mut stage, "file-names");
    let checked = item(&mut stage, "names-menu", names.last().unwrap());
    assert!(is_there(&mut stage, checked), "the cursor is in the last name");
}

#[test]
fn a_new_worktree_shows_in_the_list_and_opens_from_its_message() {
    let mut stage = open("worktrees");
    let before = copies(&mut stage).len();
    click(&mut stage, "new-worktree");
    let repo = item(&mut stage, "new-worktree-menu", "nodes");
    click(&mut stage, repo);
    assert_eq!(copies(&mut stage).len(), before + 1);
    row(&mut stage, "try/2");
    let browse = act(&mut stage).expect("the message opens the new copy");
    assert_eq!(label(&mut stage, browse.clone()), "Browse");
    click(&mut stage, browse);
    assert_eq!(act(&mut stage), None, "the message goes");
    let shown = label(&mut stage, "pick-copy");
    assert!(shown.ends_with("try/2"), "{shown}");
    assert!(!is_on(&mut stage, "tab-worktrees"));
}

#[test]
fn the_keys_choose_in_the_menu_of_a_button() {
    let mut stage = open("worktrees");
    let before = copies(&mut stage).len();
    click(&mut stage, "new-worktree");
    stage.press("down");
    stage.press("enter");
    stage.wait(EFFECT);
    assert_eq!(copies(&mut stage).len(), before + 1);
}

#[test]
fn a_worktree_with_work_goes_only_after_the_user_read_what_is_lost() {
    let mut stage = open("worktrees");
    let index = row(&mut stage, "docs/node-readme");
    click(&mut stage, ("copy-more", index));
    let remove = item(&mut stage, "copy-menu", "Remove");
    click(&mut stage, remove);
    let count = copies(&mut stage).len();
    let keep = item(&mut stage, "remove-menu", "Keep it");
    click(&mut stage, keep);
    assert_eq!(copies(&mut stage).len(), count, "nothing is removed before the answer");

    click(&mut stage, ("copy-more", index));
    let remove = item(&mut stage, "copy-menu", "Remove");
    click(&mut stage, remove);
    let lose = item(&mut stage, "remove-menu", "Remove and lose this work");
    click(&mut stage, lose);
    assert_eq!(copies(&mut stage).len(), count - 1);
}

#[test]
fn the_finished_worktrees_go_in_one_click() {
    let mut stage = open("worktrees");
    row(&mut stage, "fix/empty-page");
    click(&mut stage, "remove-finished");
    assert!(copies(&mut stage).iter().all(|copy| !copy.is_over()));
    assert!(!is_there(&mut stage, "remove-finished"));
}

#[test]
fn a_row_opens_the_files_or_the_change_of_its_copy() {
    let mut stage = open("worktrees");
    let index = row(&mut stage, "docs/node-readme");
    click(&mut stage, text(format!("copy-{index}-changes")));
    assert!(is_on(&mut stage, "tab-changes"));
    assert!(label(&mut stage, "pick-copy").ends_with("docs/node-readme"));
    click(&mut stage, "tab-worktrees");
    let index = row(&mut stage, "main");
    click(&mut stage, text(format!("copy-{index}")));
    assert!(!is_on(&mut stage, "tab-worktrees") && !is_on(&mut stage, "tab-changes"));
}

#[test]
fn a_revert_of_a_file_can_be_undone() {
    let mut stage = open("files-change");
    click(&mut stage, "file-more");
    let revert = item(&mut stage, "change-menu", "Revert to the last commit");
    click(&mut stage, revert);
    let undo = act(&mut stage).expect("the message takes the revert back");
    assert_eq!(label(&mut stage, undo.clone()), "Undo");
    click(&mut stage, undo);
    assert_eq!(act(&mut stage), None);
}

#[test]
fn the_foot_says_where_the_user_writes() {
    let mut stage = open("files-write");
    assert!(is_there(&mut stage, "save") && is_there(&mut stage, "discard"));
    click(&mut stage, "discard");
    assert!(!is_there(&mut stage, "save"));
}
