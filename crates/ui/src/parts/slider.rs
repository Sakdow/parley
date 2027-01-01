//! A number that the user drags, and the drag that a card uses too.

use super::On;
use crate::{Tokens as _, size};
use gpui_kit::{
    AnyElement, App, Bounds, DispatchPhase, ElementId, HitboxBehavior, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, TestSupportExt as _, Window, accesskit::Role, canvas,
    div, prelude::*, px,
};
use std::{ops::RangeInclusive, rc::Rc};

const WIDE: f32 = 120.;
const HIGH: f32 = 24.;
const THUMB: f32 = 12.;

/// A moment of a drag. `start` is what the element was when the user pressed it.
pub(super) struct Drag<T> {
    pub start: T,
    pub pressed: Point<Pixels>,
    pub at: Point<Pixels>,
    pub bounds: Bounds<Pixels>,
    /// The user released it.
    pub done: bool,
}

/// Covers its parent and follows the mouse from a press on it to the release, also outside it.
pub(super) fn drag_area<T: Copy + 'static>(
    id: impl Into<ElementId>,
    start: T,
    on_drag: impl Fn(Drag<T>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let held = window.use_keyed_state(id, cx, |_, _| None::<(Point<Pixels>, T)>);
    let on_drag: On<Drag<T>> = Rc::new(on_drag);
    let area =
        |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| window.insert_hitbox(bounds, HitboxBehavior::Normal);
    let listen = move |bounds: Bounds<Pixels>, area: gpui_kit::Hitbox, window: &mut Window, _: &mut App| {
        window.on_mouse_event({
            let (held, on_drag) = (held.clone(), on_drag.clone());
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !area.is_hovered(window) {
                    return;
                }
                let pressed = event.position;
                held.update(cx, |held, _| *held = Some((pressed, start)));
                on_drag(Drag { start, pressed, at: pressed, bounds, done: false }, window, cx);
            }
        });
        window.on_mouse_event({
            let (held, on_drag) = (held.clone(), on_drag.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let Some((pressed, start)) = *held.read(cx) else { return };
                // The release happened where the window does not see it.
                let done = event.pressed_button != Some(MouseButton::Left);
                if done {
                    held.update(cx, |held, _| *held = None);
                }
                on_drag(Drag { start, pressed, at: event.position, bounds, done }, window, cx);
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
                return;
            }
            if let Some((pressed, start)) = held.update(cx, |held, _| held.take()) {
                on_drag(Drag { start, pressed, at: event.position, bounds, done: true }, window, cx);
            }
        });
    };
    canvas(area, listen).absolute().top_0().left_0().size_full().into_any_element()
}

/// What a slider says while the user moves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slid {
    pub value: u16,
    /// The user released it, or used a key.
    pub done: bool,
}

/// A number between two others on a short line. The arrow keys move it by one step.
#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    name: SharedString,
    value: u16,
    range: RangeInclusive<u16>,
    step: u16,
    unit: &'static str,
    on_slide: Option<On<Slid>>,
}

impl Slider {
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        value: u16,
        range: RangeInclusive<u16>,
    ) -> Self {
        Self { id: id.into(), name: name.into(), value, range, step: 1, unit: "", on_slide: None }
    }

    pub fn step(mut self, step: u16) -> Self {
        self.step = step.max(1);
        self
    }

    /// After the number, for a screen reader.
    pub fn unit(mut self, unit: &'static str) -> Self {
        self.unit = unit;
        self
    }

    pub fn on_slide(mut self, action: impl Fn(Slid, &mut Window, &mut App) + 'static) -> Self {
        self.on_slide = Some(Rc::new(action));
        self
    }
}

/// The number for a place on the line, from 0 to 1.
fn value_at(part: f32, range: &RangeInclusive<u16>, step: u16) -> u16 {
    let (least, most) = (*range.start(), *range.end());
    let steps = (part.clamp(0., 1.) * f32::from(most - least) / f32::from(step)).round() as u16;
    (least + steps * step).min(most)
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let Self { id, name, value, range, step, unit, on_slide } = self;
        let (least, most) = (*range.start(), *range.end());
        let value = value.clamp(least, most);
        let part = f32::from(value - least) / f32::from((most - least).max(1));
        let slide = on_slide.clone();
        let keys = range.clone();
        let drag = move |drag: Drag<()>, window: &mut Window, cx: &mut App| {
            let from = f32::from(drag.at.x - drag.bounds.left()) - THUMB / 2.;
            if let Some(slide) = &slide {
                slide(Slid { value: value_at(from / (WIDE - THUMB), &range, step), done: drag.done }, window, cx);
            }
        };
        let area = drag_area((id.clone(), "held"), (), drag, window, cx);
        let pressed = move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let (least, most) = (*keys.start(), *keys.end());
            let value = match event.keystroke.key.as_str() {
                "left" | "down" => value.saturating_sub(step).max(least),
                "right" | "up" => value.saturating_add(step).min(most),
                "home" => least,
                "end" => most,
                _ => return,
            };
            cx.stop_propagation();
            if let Some(slide) = &on_slide {
                slide(Slid { value, done: true }, window, cx);
            }
        };
        let middle = |height: f32| px((HIGH - 2. - height) / 2.);
        div()
            .id(id)
            .test_support()
            .role(Role::Slider)
            .aria_label(name)
            .aria_numeric_value(f64::from(value))
            .aria_min_numeric_value(f64::from(least))
            .aria_max_numeric_value(f64::from(most))
            .aria_numeric_value_step(f64::from(step))
            .aria_value(SharedString::from(format!("{value}{unit}")))
            .tab_index(0)
            .relative()
            .flex_none()
            .w(px(WIDE + 2.))
            .h(px(HIGH))
            .rounded(px(size::RADIUS_SMALL))
            .border_1()
            .border_color(c.line.opacity(0.))
            .cursor_pointer()
            .focus_visible(move |s| s.border_color(c.text_strong))
            .on_key_down(pressed)
            .child(div().absolute().left_0().w(px(WIDE)).top(middle(4.)).h(px(4.)).rounded(px(2.)).bg(c.line_strong))
            .child(
                div()
                    .absolute()
                    .left(px(part * (WIDE - THUMB)))
                    .top(middle(THUMB))
                    .size(px(THUMB))
                    .rounded(px(2.))
                    .bg(c.text_strong),
            )
            .child(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_the_line_gives_a_whole_step() {
        let range = 100..=400;
        assert_eq!([-1., 0., 0.5, 1., 2.].map(|part| value_at(part, &range, 5)), [100, 100, 250, 400, 400]);
        assert_eq!(value_at(0.51, &range, 5), 255);
        assert_eq!(value_at(1., &(0..=7), 5), 5, "the last whole step");
    }
}
