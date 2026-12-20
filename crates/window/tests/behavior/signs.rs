//! The sign of a workspace: the band at the top of the sidebar, the list that it opens and the line along the top.

use crate::common::*;
use protocol::{Command, WorkspaceLook};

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
