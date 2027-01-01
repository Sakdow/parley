//! A file that the user drops on the window goes with the message, and shows before the message leaves.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use demo::Demo;
use protocol::{Attachment, ThreadId};
use stage::Stage;
use std::path::PathBuf;
use ui::prelude::*;

const ZONE: &str = "drop-zone-th_tools";

fn dropped(files: impl IntoIterator<Item = PathBuf>) -> Stage {
    let mut stage = open("chat-tools");
    stage.carry(files, "message");
    stage.drop_on("message");
    stage.wait(EFFECT);
    stage
}

fn sent(stage: &mut Stage) -> Vec<Attachment> {
    let thread = ThreadId::from("th_tools");
    replica(stage, |replica| replica.open[&thread].turns.values().last().unwrap().attachments.clone())
}

#[test]
fn the_page_shows_where_a_file_goes_and_a_file_that_leaves_takes_it_away() {
    let mut stage = open("chat-tools");
    assert!(!is_there(&mut stage, text(ZONE)));
    stage.carry([Demo::picture()], "log");
    assert_eq!(label(&mut stage, text(ZONE)), "Drop to attach");
    stage.carry_away();
    assert!(!is_there(&mut stage, text(ZONE)));
    assert!(!is_there(&mut stage, ("chip", 0usize)));
}

#[test]
fn a_drop_on_any_place_of_the_page_attaches_the_picture() {
    let mut stage = open("chat-tools");
    stage.carry([Demo::picture()], "message");
    stage.carry_to("log");
    stage.drop_on("log");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("chip", 0usize)), "pipeline.png");
    assert!(!is_there(&mut stage, text(ZONE)));

    stage.write("Why is the last step empty?");
    stage.press("alt-enter");
    stage.wait(ANSWER);
    assert_eq!(sent(&mut stage), [Attachment::Image { path: Demo::picture() }]);
    assert!(!is_there(&mut stage, ("chip", 0usize)), "the box is empty for the next message");
}

#[test]
fn a_file_that_is_no_picture_has_its_line_and_each_file_goes_away_alone() {
    let mut stage = dropped([Demo::picture(), Demo::note()]);
    assert_eq!(label(&mut stage, ("chip", 0usize)), "pipeline.png");
    assert_eq!(label(&mut stage, ("chip", 1usize)), "readme.md");
    stage.click_in(("chip", 0usize), "remove");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("chip", 0usize)), "readme.md");
    stage.click_in(("chip", 0usize), "remove");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("chip", 0usize)));
}

#[test]
fn the_same_file_goes_one_time() {
    let mut stage = dropped([Demo::picture(), Demo::picture()]);
    stage.carry([Demo::picture()], "message");
    stage.drop_on("message");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("chip", 0usize)) && !is_there(&mut stage, ("chip", 1usize)));
}

#[test]
fn a_file_that_is_gone_says_it() {
    let mut stage = dropped([PathBuf::from("/nowhere/plan.png")]);
    assert_eq!(label(&mut stage, ("chip", 0usize)), "plan.png");
    stage.click_in(("chip", 0usize), "remove");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("chip", 0usize)));
}

#[test]
fn many_files_stay_in_a_list_that_scrolls() {
    let files = (0..200).map(|at| PathBuf::from(format!("/nowhere/orders-{at}.csv")));
    let mut stage = dropped(files);
    assert!(is_there(&mut stage, ("chip", 0usize)));
    assert!(!is_there(&mut stage, ("chip", 150usize)), "only the lines that show are drawn");
    let page = stage.find("log").unwrap().bounds();
    assert!(page.size.height > px(200.), "the conversation keeps its place");
}

#[test]
fn a_picture_of_a_message_opens_in_the_window() {
    let mut stage = open("chat-pictures");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("sent", 0usize)), "pipeline.png");
    assert!(is_there(&mut stage, ("sent", 1usize)), "a file that is no picture has its name");
    stage.click(("sent", 0usize));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, "image-viewer"));
    stage.press("escape");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "image-viewer"));
}

/// The user acts during the movements, which end where the user left them.
fn moving(mut stage: Stage) -> Stage {
    stage.update(|cx| Look::default().apply(cx));
    stage.wait(ANSWER);
    stage
}

#[test]
fn a_picture_that_comes_back_while_it_leaves_stays() {
    let mut stage = moving(dropped([Demo::picture()]));
    stage.click_in(("chip", 0usize), "remove");
    assert!(!is_there(&mut stage, ("chip", 0usize)));
    stage.carry([Demo::picture()], "message");
    stage.drop_on("message");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, ("chip", 0usize)), "pipeline.png");
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("chip", 0usize)), "pipeline.png");
}

#[test]
fn a_message_leaves_while_its_picture_develops() {
    let mut stage = moving(open("chat-tools"));
    stage.carry([Demo::picture()], "message");
    stage.drop_on("message");
    stage.wait(ANSWER);
    stage.write("Why is the last step empty?");
    stage.press("alt-enter");
    stage.press("alt-enter");
    stage.wait(EFFECT);
    assert_eq!(sent(&mut stage), [Attachment::Image { path: Demo::picture() }]);
    assert!(!is_there(&mut stage, ("chip", 0usize)));
}

#[test]
fn a_folder_says_that_it_is_one() {
    let mut stage = dropped([PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests")]);
    assert_eq!(label(&mut stage, ("chip", 0usize)), "tests, folder");
}
