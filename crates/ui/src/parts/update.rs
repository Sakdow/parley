//! The place of a new version of the app, beside the mark of the top bar: the step of its install, then one button.

use super::tip;
use crate::{
    Layout as _, Tokens as _, Type as _, motion,
    pixel::{FillFacts, FillStep, Filling, Points, owl::Shape},
    size,
};
use gpui_kit::{
    AnyElement, App, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};
use std::time::Instant;

/// The place keeps one width during the install, so the bar does not move when the number of the download gets longer.
const WIDE: f32 = 100.;
/// The width of the place for the longest button.
const WIDEST: f32 = 118.;
/// The seconds that the place takes to open or to close, and that its content takes to come from the left.
const OPENS: f32 = 0.26;
const COMES: f32 = 0.38;

/// What the place shows. A content with another name comes in its own movement.
struct Room {
    name: Option<&'static str>,
    /// The width before its last change, and the one after it.
    wide: (f32, f32),
    sized: Option<Instant>,
    changed: Option<Instant>,
}

/// Shows `content` under its name, or closes the place. The rest of the bar slides, and never jumps. A `long` content
/// gets more room.
pub fn update_place(
    content: Option<(&'static str, AnyElement)>,
    long: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let now = cx.background_executor().now();
    let name = content.as_ref().map(|(name, _)| *name);
    let full = match name {
        None => 0.,
        Some(_) if long => WIDEST,
        Some(_) => WIDE,
    };
    let room = window.use_keyed_state("update-place", cx, |_, _| Room {
        name,
        wide: (full, full),
        sized: None,
        changed: None,
    });
    let still = motion::is_still(cx);
    let gone = |at: Option<Instant>| at.filter(|_| !still).map_or(f32::MAX, |at| now.duration_since(at).as_secs_f32());
    let wide = |room: &Room| {
        let part = motion::ease_out((gone(room.sized) / OPENS).min(1.));
        room.wide.0 + (room.wide.1 - room.wide.0) * part
    };
    if room.read(cx).name != name || room.read(cx).wide.1 != full {
        room.update(cx, |room, _| {
            if room.wide.1 != full {
                (room.wide, room.sized) = ((wide(room), full), Some(now));
            }
            (room.name, room.changed) = (name, Some(now));
        });
    }
    let (wide, changed) = (wide(room.read(cx)), gone(room.read(cx).changed));
    if changed < COMES {
        window.request_animation_frame();
    }
    let come = motion::ease_out((changed / COMES).min(1.));
    let content = content.map(|(_, content)| {
        div().row().flex_none().max_w(px(WIDEST * come)).overflow_hidden().opacity(come).child(content)
    });
    (wide > 0.).then(|| {
        div().row().flex_none().h(px(size::BUTTON)).w(px(wide)).overflow_hidden().children(content).into_any_element()
    })
}

/// The step of the install in words.
pub fn update_step(text: impl Into<SharedString>, detail: impl Into<SharedString>, cx: &App) -> AnyElement {
    let text = text.into();
    div()
        .id("update-step")
        .test_support()
        .role(Role::Status)
        .aria_label(text.clone())
        .pl(px(4.))
        .type_small()
        .whitespace_nowrap()
        .text_color(cx.colors().text_soft)
        .tooltip(tip(detail))
        .child(text)
        .into_any_element()
}

/// The mark of the app while a new version comes, in place of [`super::Mark`] at its small size.
pub fn update_mark(id: impl Into<ElementId>, step: FillStep) -> Points<Filling> {
    Points::new(id, FillFacts { shape: Shape::SMALL, step })
}
