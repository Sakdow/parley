//! What moves over the whole window: the owl that opens the app, a new theme and a new workspace. The page takes the
//! clicks all the time, and without motion each change is there at once.

use crate::common::*;
use protocol::{Command, ThemeChoice};
use stage::Stage;
use std::time::Duration;
use ui::prelude::*;
use window::{
    Page, Shell,
    client::Ask as _,
    go::{Go, Target},
    screens,
};

/// The first window of the program, with its motion.
fn first_window() -> Stage {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    moves(&mut stage);
    stage.update(screens::install_demo);
    open_window(&mut stage);
    stage
}

fn open_window(stage: &mut Stage) {
    let page = Page::Thread("th_bug".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
}

fn is_dark(stage: &mut Stage) -> bool {
    stage.update(|cx| ui::Design::global(cx).look.dark)
}

fn choose(stage: &mut Stage, theme: ThemeChoice) {
    stage.update(|cx| {
        let settings = protocol::Settings { theme, ..cx.replica().settings.clone() };
        cx.command(Command::UpdateSettings(settings.into()));
    });
}

#[test]
fn the_owl_opens_the_first_window_over_a_page_that_is_there() {
    let mut stage = first_window();
    frames(&mut stage, Duration::from_millis(100));
    assert!(is_there(&mut stage, "opening"));
    assert!(is_there(&mut stage, "to-work"), "the page is under the veil");
    frames(&mut stage, Duration::from_millis(2_400));
    assert!(!is_there(&mut stage, "opening"), "it ends alone");
    open_window(&mut stage);
    frames(&mut stage, Duration::from_millis(100));
    assert!(!is_there(&mut stage, "opening"), "the second window has none");
}

#[test]
fn a_click_during_the_opening_works_and_sends_the_owl_to_its_place() {
    let mut stage = first_window();
    frames(&mut stage, Duration::from_millis(200));
    stage.click("home");
    frames(&mut stage, Duration::from_millis(500));
    assert!(!is_there(&mut stage, "opening"));
    assert!(!is_there(&mut stage, "to-work"), "the click opened the page Work");
}

#[test]
fn a_key_sends_the_owl_to_its_place_too() {
    let mut stage = first_window();
    frames(&mut stage, Duration::from_millis(200));
    stage.press("escape");
    frames(&mut stage, Duration::from_millis(500));
    assert!(!is_there(&mut stage, "opening"));
}

#[test]
fn without_motion_nothing_opens_the_window() {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(screens::install_demo);
    open_window(&mut stage);
    assert!(!is_there(&mut stage, "opening"));
}

#[test]
fn a_new_theme_changes_under_the_points() {
    let mut stage = open("thread");
    moves(&mut stage);
    let was = is_dark(&mut stage);
    let theme = if was { ThemeChoice::Light } else { ThemeChoice::Dark };
    choose(&mut stage, theme);
    frames(&mut stage, Duration::from_millis(100));
    assert_eq!(is_dark(&mut stage), was, "the points grow over the old theme");
    frames(&mut stage, Duration::from_millis(150));
    assert_ne!(is_dark(&mut stage), was);
}

#[test]
fn two_themes_in_a_row_end_on_the_last_one() {
    let mut stage = open("thread");
    moves(&mut stage);
    let was = is_dark(&mut stage);
    let (one, two) =
        if was { (ThemeChoice::Light, ThemeChoice::Dark) } else { (ThemeChoice::Dark, ThemeChoice::Light) };
    choose(&mut stage, one);
    frames(&mut stage, Duration::from_millis(60));
    choose(&mut stage, two);
    frames(&mut stage, Duration::from_millis(700));
    assert_eq!(is_dark(&mut stage), was);
}

#[test]
fn a_theme_that_comes_back_at_once_sends_its_points_back() {
    let mut stage = open("thread");
    moves(&mut stage);
    let was = is_dark(&mut stage);
    let (one, two) =
        if was { (ThemeChoice::Light, ThemeChoice::Dark) } else { (ThemeChoice::Dark, ThemeChoice::Light) };
    let before = stage.image().expect("an image");
    choose(&mut stage, one);
    frames(&mut stage, Duration::from_millis(60));
    choose(&mut stage, two);
    frames(&mut stage, Duration::from_millis(105));
    let now = stage.image().expect("an image");
    let changed = before.pixels().zip(now.pixels()).filter(|(one, two)| one != two).count();
    let all = before.pixels().len();
    assert!(changed * 20 < all, "the points cover the window: {changed} of {all}");
}

#[test]
fn a_new_workspace_comes_under_the_points() {
    let mut stage = open("thread");
    let here = |stage: &mut Stage| label(stage, "workspace");
    let was = here(&mut stage);
    let others = replica(&mut stage, |replica| {
        let all = replica.workspaces.values().filter(|workspace| !was.contains(&workspace.name));
        all.map(|workspace| (workspace.id.clone(), workspace.name.clone())).collect::<Vec<_>>()
    });
    moves(&mut stage);
    let go = |stage: &mut Stage, at: usize| {
        let target = Target::Workspace(Some(others[at].0.clone()));
        stage.in_window(|window, cx| window.dispatch_action(Box::new(Go(target)), cx));
    };
    go(&mut stage, 0);
    frames(&mut stage, Duration::from_millis(150));
    assert_eq!(here(&mut stage), was, "the points are on their way");
    frames(&mut stage, Duration::from_millis(500));
    assert!(here(&mut stage).contains(&others[0].1));
    if others.len() > 1 {
        go(&mut stage, 1);
        frames(&mut stage, Duration::from_millis(500));
        assert!(here(&mut stage).contains(&others[1].1), "the next change works too");
    }
}
