//! A message that did not leave because the folder of its repository is gone.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{RepoId, TurnState};
use std::path::PathBuf;

#[test]
fn the_folder_with_the_same_history_takes_the_place_of_the_old_one() {
    let mut stage = open("chat-moved");
    assert!(is_there(&mut stage, ("moved-choose", 1usize)), "the card proposes to choose the folder");
    assert_eq!(label(&mut stage, ("moved-use", 0usize)), "Utiliser ce dossier");

    stage.click(("moved-use", 0usize));
    stage.wait(EFFECT);
    let path = replica(&mut stage, |replica| replica.repos[&RepoId::from("repo_pages")].path.clone());
    assert_eq!(path, PathBuf::from("/home/you/dev/pages-v2"));
    let state = replica(&mut stage, |replica| {
        replica.open[&"th_moved".into()].turns.values().find(|turn| turn.index == 1).unwrap().state.clone()
    });
    assert!(!matches!(state, TurnState::Failed { .. }), "the message leaves again: {state:?}");
    assert!(!is_there(&mut stage, ("moved-choose", 1usize)), "the card is gone");
}
