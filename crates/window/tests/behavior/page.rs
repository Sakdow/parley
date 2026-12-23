//! A Markdown file as a page, a Mermaid file as a diagram, and a diagram in the whole panel.

use crate::common::*;
use stage::Stage;
use std::time::Duration;
use ui::{OpenPath, prelude::*};
use window::go::{Go, Target};

const LOAD: Duration = Duration::from_millis(400);

fn go(stage: &mut Stage, path: &str, line: Option<u32>) {
    let file = Target::File { repo: "repo_nodes".into(), path: path.into(), line };
    dispatch(stage, Go(file));
    stage.wait(LOAD);
}

fn path(stage: &mut Stage) -> String {
    label(stage, "path").split(". ").next().unwrap_or_default().to_string()
}

#[test]
fn a_markdown_file_opens_as_a_page_and_a_line_opens_its_text() {
    let mut stage = open("page");
    assert_eq!(path(&mut stage), "search/README.md");
    assert!(is_there(&mut stage, "document") && !is_there(&mut stage, "editor"));
    stage.click(("view", 1_usize));
    assert!(is_there(&mut stage, "editor") && !is_there(&mut stage, "document"));
    stage.click(("view", 0_usize));
    assert!(is_there(&mut stage, "document"));
    go(&mut stage, "search/README.md", Some(12));
    assert!(is_there(&mut stage, "editor"), "a line is in the text");
}

#[test]
fn a_link_of_a_text_opens_the_file_in_the_panel() {
    let mut stage = open("page");
    dispatch(&mut stage, OpenPath { path: "search/db.ts".into(), line: Some(12) });
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/db.ts");
    assert!(is_there(&mut stage, "editor"));
    dispatch(&mut stage, OpenPath { path: "/not/in/a/repository.md".into(), line: None });
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/db.ts", "a file outside the repositories does not open");
}

#[test]
fn a_link_to_a_page_leaves_the_panel_for_the_browser() {
    let mut stage = open("page");
    dispatch(&mut stage, OpenPath { path: "search/mockup.html".into(), line: None });
    stage.wait(LOAD);
    assert_eq!(path(&mut stage), "search/README.md", "the app of the system opens a page");
}

#[test]
fn a_mermaid_file_opens_as_a_diagram() {
    let mut stage = open("mermaid");
    assert!(is_there(&mut stage, "diagram-page") && !is_there(&mut stage, "editor"));
    stage.click(("view", 1_usize));
    assert!(is_there(&mut stage, "editor") && !is_there(&mut stage, "diagram-page"));
}

#[test]
fn escape_leaves_a_diagram_for_what_was_there_before() {
    let mut stage = open("page");
    dispatch(&mut stage, ui::ExpandDiagram("flowchart LR\n  A --> B".into()));
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "diagram-page") && !is_there(&mut stage, "document"));
    stage.press("escape");
    stage.wait(LOAD);
    assert!(is_there(&mut stage, "document") && !is_there(&mut stage, "diagram-page"));
}
