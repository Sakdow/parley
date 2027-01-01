//! The map of a pull request: its levels, what it shows, the search, the scale, the card, and the way to a comment.

use crate::common::*;
use gpui_kit::{point, px, test::TestWindowExt as _};
use protocol::PullId;
use stage::Stage;
use std::{collections::HashSet, time::Duration};
use ui::prelude::*;
use window::{MIN_SIZE, screens};

const FILES: usize = 1;
/// `pages/split.py`, a file that changes.
const SPLIT: usize = 2;
/// The functions `ingest`, `ingest_page` and `insert_parts`. The last one has comments.
const INGEST: usize = 1;
const PAGE: usize = 2;
const INSERT: usize = 5;

/// The places of the tabs of the page.
const REVIEW: usize = 1;
const DIFF: usize = 2;

fn click(stage: &mut Stage, id: impl Into<ElementId>) {
    stage.click(id);
    stage.wait(EFFECT);
}

fn press(stage: &mut Stage, key: &str) {
    stage.press(key);
    stage.wait(EFFECT);
}

fn parts(stage: &mut Stage) -> Vec<String> {
    let found = (0..16_usize).filter_map(|at| stage.find(("map-part", at)));
    found.filter_map(|part| part.label().map(str::to_string)).collect()
}

fn is_on(stage: &mut Stage, id: impl Into<ElementId>) -> bool {
    stage.find(id).is_some_and(|found| found.selected() == Some(true))
}

fn place(stage: &mut Stage, part: usize) -> Point<Pixels> {
    stage.find(("map-part", part)).expect("the part is on the map").bounds().center()
}

fn show(stage: &mut Stage, name: &str) {
    click(stage, "map-version");
    let item = item(stage, "map-version-menu", name);
    click(stage, item);
}

#[test]
fn each_level_has_its_parts() {
    let mut stage = open("review-map");
    let modules = parts(&mut stage);
    assert!(modules.contains(&"query".into()) && modules.contains(&"Tests".into()), "{modules:?}");
    assert!(modules.contains(&"nodes".into()), "another repo still reads a removed name");
    click(&mut stage, ("map-depth", FILES));
    assert!(parts(&mut stage).contains(&"query.py".into()));
    click(&mut stage, ("map-depth", 2_usize));
    assert!(parts(&mut stage).contains(&"insert_parts".into()));
}

#[test]
fn the_map_shows_the_code_before_and_after() {
    let mut stage = open("review-map-functions");
    let has_new = |stage: &mut Stage| parts(stage).contains(&"merge".into());
    assert!(has_new(&mut stage));
    show(&mut stage, "Before");
    assert!(!has_new(&mut stage) && !is_there(&mut stage, "map-card"), "the old code has no change to list");
    show(&mut stage, "After");
    assert!(has_new(&mut stage));
    assert!(!parts(&mut stage).contains(&"nodes".into()));
}

#[test]
fn what_did_not_change_and_the_tests_can_hide() {
    let mut stage = open("review-map");
    show(&mut stage, "Hide what did not change");
    assert!(!parts(&mut stage).contains(&"cli".into()));
    show(&mut stage, "Hide the tests");
    assert!(!parts(&mut stage).contains(&"Tests".into()));
    show(&mut stage, "Show the tests");
    show(&mut stage, "Show what did not change");
    let all = parts(&mut stage);
    assert!(all.contains(&"cli".into()) && all.contains(&"Tests".into()));
}

#[test]
fn enter_in_the_search_picks_the_first_part() {
    let mut stage = open("review-map-find");
    press(&mut stage, "enter");
    assert!(is_on(&mut stage, ("map-part", SPLIT)) && is_there(&mut stage, "map-code"));
}

#[test]
fn escape_empties_the_search_then_leaves_the_part() {
    let mut stage = open("review-map-find");
    press(&mut stage, "escape");
    press(&mut stage, "enter");
    assert!(!is_there(&mut stage, "map-code"), "an empty search finds nothing");
    click(&mut stage, ("map-part", SPLIT));
    press(&mut stage, "escape");
    assert!(!is_on(&mut stage, ("map-part", SPLIT)) && is_there(&mut stage, "map-board"));
}

#[test]
fn the_buttons_and_the_keys_change_the_scale() {
    let mut stage = open("review-map");
    let fit = label(&mut stage, "map-fit");
    click(&mut stage, "map-more");
    assert_ne!(label(&mut stage, "map-fit"), fit);
    click(&mut stage, "map-fit");
    assert_eq!(label(&mut stage, "map-fit"), fit);
    click(&mut stage, ("point", 1_usize));
    press(&mut stage, "-");
    assert_ne!(label(&mut stage, "map-fit"), fit);
    press(&mut stage, "0");
    assert_eq!(label(&mut stage, "map-fit"), fit);
}

#[test]
fn the_user_moves_the_map_and_a_click_beside_the_parts_leaves_the_part() {
    let mut stage = open("review-map-files");
    click(&mut stage, ("map-part", SPLIT));
    let before = place(&mut stage, SPLIT);
    let board = stage.find("map-board").expect("the map is on the page").bounds();
    let empty = board.origin + point(px(60.), board.size.height / 2.);
    stage.in_window(|window, cx| window.drag(empty, empty + point(px(40.), px(30.)), cx));
    stage.wait(ANSWER);
    let moved = place(&mut stage, SPLIT) - before;
    assert_eq!((moved.x, moved.y), (px(40.), px(30.)));
    assert!(is_on(&mut stage, ("map-part", SPLIT)), "a move leaves nothing");

    stage.in_window(|window, cx| window.click_at("map-board", point(px(60.), board.size.height / 2.), cx));
    stage.wait(ANSWER);
    assert!(!is_on(&mut stage, ("map-part", SPLIT)));
}

#[test]
fn a_part_leads_to_what_reads_it() {
    let mut stage = open("review-map-pick");
    let reader = label(&mut stage, ("map-link", 0_usize));
    click(&mut stage, ("map-link", 0_usize));
    let at = (0..16_usize).find(|at| is_on(&mut stage, ("map-part", *at))).expect("a part is picked");
    assert_eq!(label(&mut stage, ("map-part", at)), reader);
    click(&mut stage, "map-close");
    assert!(!is_on(&mut stage, ("map-part", at)));
}

#[test]
fn an_ignored_name_leaves_the_map() {
    let mut stage = open("review-map-reader");
    assert!(is_there(&mut stage, ("reader", 0_usize)));
    click(&mut stage, "ignore-name");
    assert!(!parts(&mut stage).contains(&"nodes".into()) && !is_there(&mut stage, ("point", 0_usize)));
}

#[test]
fn a_comment_leads_through_the_code() {
    let mut stage = open("review-map-functions");
    click(&mut stage, ("map-comments", INSERT));
    assert!(is_on(&mut stage, ("map-part", INSERT)), "the way starts at the comment");
    assert_eq!(label(&mut stage, ("map-step", 0_usize)), "ingest calls ingest_page");
    click(&mut stage, ("map-step", 0_usize));
    assert!(is_on(&mut stage, ("map-part", INGEST)));
    press(&mut stage, "down");
    assert!(is_on(&mut stage, ("map-part", PAGE)));
}

#[test]
fn the_ways_follow_each_other_and_lead_to_the_comment() {
    let mut stage = open("review-map-way");
    let mut starts = HashSet::new();
    for _ in 0..4 {
        starts.insert(label(&mut stage, ("map-step", 0_usize)));
        click(&mut stage, "map-next");
    }
    let all = ["ask calls search", "ingest calls ingest_page"].map(str::to_string);
    assert_eq!(starts, HashSet::from(all), "the four comments are in two functions");
    click(&mut stage, "map-previous");
    click(&mut stage, "map-next");
    click(&mut stage, "map-read");
    assert!(is_on(&mut stage, ("pull-tabs", REVIEW)) && is_there(&mut stage, "card-rm_text"));
}

#[test]
fn the_squares_go_along_a_way_and_the_user_never_waits_for_them() {
    let mut stage = open("review-map-functions");
    moves(&mut stage);
    click(&mut stage, ("map-comments", INSERT));
    frames(&mut stage, Duration::from_millis(500));
    let first = label(&mut stage, ("map-step", 0_usize));
    let mut starts = HashSet::from([first]);
    for _ in 0..3 {
        click(&mut stage, "map-next");
        starts.insert(label(&mut stage, ("map-step", 0_usize)));
    }
    assert_eq!(starts.len(), 2, "each click shows its way at once");
    frames(&mut stage, Duration::from_secs(3));
    press(&mut stage, "escape");
    assert!(!is_there(&mut stage, ("map-step", 0_usize)));
}

#[test]
fn a_file_without_a_place_opens_from_the_list() {
    let mut stage = open("review-map-aside");
    assert_eq!(label(&mut stage, ("map-aside-menu", 0_usize)), "README.md");
    click(&mut stage, ("map-aside-menu", 0_usize));
    assert!(is_on(&mut stage, ("pull-tabs", DIFF)) && !is_there(&mut stage, "map-board"));
}

#[test]
fn the_user_marks_a_file_from_the_map() {
    let mut stage = open("review-map-pick");
    let is_read = |stage: &mut Stage| {
        replica(stage, |replica| {
            replica.pulls[&PullId::from("pr_7")].review.read.iter().any(|path| path == "pages/split.py")
        })
    };
    let before = is_read(&mut stage);
    click(&mut stage, "map-viewed");
    assert_ne!(is_read(&mut stage), before);
}

#[test]
fn the_user_writes_on_a_part() {
    let mut stage = open("review-map-pick");
    click(&mut stage, "map-write");
    assert!(is_on(&mut stage, ("pull-tabs", DIFF)));
    assert!(is_there(&mut stage, "add-message"), "the field of the message is open on the line");
}

#[test]
fn the_list_of_the_changes_folds_on_a_small_page() {
    let screen = screens::all().into_iter().find(|screen| screen.name == "review-map").expect("the screen exists");
    let size = (f32::from(MIN_SIZE.width), 700.);
    let mut stage = screen.open_at(Look::default(), size).expect("the screen opens");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, "map-card"));
    click(&mut stage, "map-unfold");
    assert!(is_there(&mut stage, "map-card"));
    click(&mut stage, "map-fold");
    assert!(!is_there(&mut stage, "map-card"));
}

#[test]
fn the_part_comes_beside_its_card() {
    let screen = screens::all().into_iter().find(|screen| screen.name == "review-map-pick").expect("the screen exists");
    let mut stage = screen.open_at(Look::default(), (960., 700.)).expect("the screen opens");
    stage.wait(EFFECT);
    let part = stage.find(("map-part", SPLIT)).expect("the part is on the map").bounds();
    let card = stage.find("map-card").expect("the card is open").bounds();
    assert!(part.right() <= card.left(), "{part:?} is under {card:?}");
}

#[test]
fn a_pull_request_with_nothing_to_link_opens_its_file() {
    let mut stage = open("review-map-empty");
    assert!(!is_there(&mut stage, "map-board"));
    click(&mut stage, "map-see");
    assert!(is_on(&mut stage, ("pull-tabs", DIFF)));
}
