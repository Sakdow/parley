//! Each named screen opens at the size of the images and at the smallest width of a window. No button goes out of the
//! window or out of the identified element that holds it, on the left or on the right. An element that stands outside its parent on purpose has its
//! own id, so it holds its buttons.
//!
//! `tests/screens.known` lists the defects that wait for a correction. A new defect fails the test, and so does a line
//! of the list that no screen shows any more. The list can only get shorter.
#![allow(clippy::unwrap_used, reason = "a test stops at the first error")]

use gpui_kit::{Bounds, ElementId, Pixels, Role, Window, base::test_support};
use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet, HashMap},
    panic::{self, AssertUnwindSafe},
    path::Path,
};
use ui::prelude::*;
use window::{MIN_SIZE, screens};

/// A button can go over the edge of what holds it by this much, for its ring of focus.
const SLACK: f32 = 1.;

#[test]
fn each_screen_keeps_its_buttons_inside_at_the_size_of_the_images() {
    check(stage::SIZE);
}

/// The test looks at the sides only, so the height of the images keeps the scripts of the screens on the screen.
#[test]
fn each_screen_keeps_its_buttons_inside_at_the_smallest_width() {
    check((f32::from(MIN_SIZE.width), stage::SIZE.1));
}

fn check(size: (f32, f32)) {
    // The defect without its measures, so a move of a few points keeps the same line, and the measures.
    let mut found = BTreeMap::new();
    for screen in screens::all() {
        let opened = panic::catch_unwind(AssertUnwindSafe(|| {
            let mut stage = screen.open_at(Look::default(), size).unwrap();
            stage.wait(crate::common::ANSWER);
            stage.in_window(|window, _| out_of_place(window))
        }));
        let defects = opened.unwrap_or_else(|stop| vec![(format!("stops: {}", reason(&*stop)), String::new())]);
        for (defect, measures) in defects {
            found.insert(format!("{} at {}: {defect}", screen.name, size.0), measures);
        }
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/screens.known");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let width = format!(" at {}: ", size.0);
    let known: BTreeSet<&str> = text.lines().filter(|line| !line.starts_with('#') && line.contains(&width)).collect();
    let new: Vec<_> = found.iter().filter(|(line, _)| !known.contains(line.as_str())).collect();
    let fixed: Vec<_> = known.iter().filter(|line| !found.contains_key(**line)).collect();
    let mut report = String::new();
    if !new.is_empty() {
        report += &format!("{} new defects. Correct the screen:\n", new.len());
        report.extend(new.iter().map(|(line, measures)| format!("{line} {measures}\n")));
    }
    if !fixed.is_empty() {
        report += &format!("{} defects are gone. Remove their lines from tests/screens.known:\n", fixed.len());
        report.extend(fixed.iter().map(|line| format!("{line}\n")));
    }
    assert!(report.is_empty(), "{report}");
}

fn out_of_place(window: &Window) -> Vec<(String, String)> {
    let all = test_support::snapshots(window);
    let by_path: HashMap<&[ElementId], _> = all.iter().map(|element| (element.path(), element)).collect();
    let page = Bounds::new(gpui_kit::point(px(0.), px(0.)), window.viewport_size());
    let mut defects = Vec::new();
    for button in all.iter().filter(|element| element.role() == Some(Role::Button) && element.visible()) {
        let path = button.path();
        let name = last(path);
        let (sides, measures) = outside(button.bounds(), page);
        if !sides.is_empty() {
            defects.push((format!("{name} goes out of the window {sides}"), measures));
            continue;
        }
        let holder = (1..path.len()).rev().find_map(|end| by_path.get(&path[..end]));
        let Some(holder) = holder.filter(|holder| holder.visible()) else { continue };
        let (sides, measures) = outside(button.bounds(), holder.bounds());
        if !sides.is_empty() {
            defects.push((format!("{name} goes out of {} {sides}", last(holder.path())), measures));
        }
    }
    defects
}

fn last(path: &[ElementId]) -> String {
    path.last().map(ToString::to_string).unwrap_or_default()
}

/// The sides where the inner box goes out, and by how many points. Up and down, a list scrolls and cuts its last
/// items, so only the left and the right count.
fn outside(inner: Bounds<Pixels>, outer: Bounds<Pixels>) -> (String, String) {
    let sides = [("left", outer.left() - inner.left()), ("right", inner.right() - outer.right())];
    let over: Vec<_> = sides.into_iter().filter(|(_, by)| *by > px(SLACK)).collect();
    let names = over.iter().map(|(side, _)| *side).collect::<Vec<_>>().join(" ");
    let measures = over.iter().map(|(_, by)| format!("{:.0}", f32::from(*by))).collect::<Vec<_>>().join(" ");
    (names, if over.is_empty() { measures } else { format!("({measures} pt)") })
}

/// The first part of the message of a panic, without the paths of elements that change from one run to the next.
fn reason(stop: &(dyn Any + Send)) -> String {
    let text = stop.downcast_ref::<String>().map(String::as_str).or_else(|| stop.downcast_ref::<&str>().copied());
    let first = text.unwrap_or("a panic").lines().next().unwrap_or_default();
    let end = [" (path", " in scope", ". Registered"].iter().filter_map(|cut| first.find(cut)).min();
    first[..end.unwrap_or(first.len())].to_string()
}
