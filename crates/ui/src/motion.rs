//! The durations and the curves. A movement explains where something comes from. A frequent action has
//! no movement.

use crate::Design;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, App, ElementId, IntoElement, Styled, px};
use std::time::Duration;

/// A part of a control that changes.
pub const FAST: Duration = Duration::from_millis(160);
/// A menu or a toast that arrives.
pub const BASE: Duration = Duration::from_millis(240);

/// Nothing says that the app waits before this time. Most of the answers come first.
const PATIENCE: Duration = Duration::from_millis(300);

/// Fast at the start, slow at the end.
pub fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(4)
}

/// Slow at each end, for something that goes from a place to another one.
pub fn ease_in_out(t: f32) -> f32 {
    if t < 0.5 { 4. * t.powi(3) } else { 1. - (2. - 2. * t).powi(3) / 2. }
}

/// Nothing moves: the user asked the system for less motion, or a test draws the window.
pub fn is_still(cx: &App) -> bool {
    Design::global(cx).look.still || cx.reduce_motion()
}

/// The element comes from below. Used one time, when it appears.
pub fn rise<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>, cx: &App) -> AnyElement {
    if is_still(cx) {
        return element.into_any_element();
    }
    element
        .with_animation(id, Animation::new(BASE).with_easing(ease_out), |element, t| {
            element.opacity(t).mt(px(8. * (1. - t)))
        })
        .into_any_element()
}

pub fn fade<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>, cx: &App) -> AnyElement {
    if is_still(cx) {
        return element.into_any_element();
    }
    element
        .with_animation(id, Animation::new(FAST).with_easing(ease_out), |element, t| element.opacity(t))
        .into_any_element()
}

/// The element shows only if it is still there after a moment, for example the text of a wait.
pub fn late<E: IntoElement + Styled + 'static>(element: E, id: impl Into<ElementId>, cx: &App) -> AnyElement {
    if is_still(cx) {
        return element.into_any_element();
    }
    let total = PATIENCE + FAST;
    let start = PATIENCE.as_secs_f32() / total.as_secs_f32();
    element
        .with_animation(id, Animation::new(total), move |element, t| {
            element.opacity(((t - start) / (1. - start)).max(0.))
        })
        .into_any_element()
}
