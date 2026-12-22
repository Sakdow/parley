//! One diagram on a whole page. The wheel zooms and the mouse moves the drawing.

use super::{
    code,
    diagram::{PAINTER, image_of, style_now, why},
};
use crate::{Button, Design, Icon, Layout as _, Tokens as _, Type as _};
use diagram::{Drawing, Fault, Part, Style};
use gpui_kit::{
    App, Bounds, Context, Div, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, Point, RenderImage, ScrollDelta, ScrollEvent, SharedString, Size, Stateful, Subscription,
    Task, TestSupportExt as _, Window, canvas, div, point, prelude::*, px, size,
};
use std::sync::Arc;

/// The space around a drawing that fits the page.
const MARGIN: f32 = 32.;
const SMALLEST: f32 = 0.1;
const LARGEST: f32 = 8.;
/// What one step of the wheel or of a button multiplies.
const STEP: f32 = 1.2;
/// The part of the page that a picture covers on each side of it, so a move shows no empty edge.
const AROUND: f32 = 0.25;

enum State {
    Drawing,
    Ready(Arc<Drawing>),
    Failed(Arc<Fault>),
}

/// Where the drawing is on the page: its scale, and its top left corner.
#[derive(Clone, Copy, PartialEq)]
struct Place {
    zoom: f32,
    left: f32,
    top: f32,
}

struct Shown {
    image: Arc<RenderImage>,
    part: Part,
}

pub struct DiagramView {
    text: SharedString,
    style: Arc<Style>,
    state: State,
    /// `None` while the drawing fits the page.
    place: Option<Place>,
    page: Bounds<Pixels>,
    shown: Option<Shown>,
    painting: Option<Task<()>>,
    drag: Option<(Point<Pixels>, Place)>,
    as_source: bool,
    focus: FocusHandle,
    _drawing: Task<()>,
    _look: Subscription,
}

impl DiagramView {
    pub fn new(text: impl Into<SharedString>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            cx.on_release(|this, cx| {
                if let Some(shown) = this.shown.take() {
                    cx.drop_image(shown.image, None);
                }
            })
            .detach();
            let mut this = Self {
                text: text.into(),
                style: style_now(cx),
                state: State::Drawing,
                place: None,
                page: Bounds::default(),
                shown: None,
                painting: None,
                drag: None,
                as_source: false,
                focus: cx.focus_handle(),
                _drawing: Task::ready(()),
                _look: cx.observe_global::<Design>(|this, cx| {
                    let style = style_now(cx);
                    if this.style != style {
                        this.style = style;
                        this.draw(cx);
                    }
                }),
            };
            this.draw(cx);
            this
        })
    }

    pub fn text(&self) -> &SharedString {
        &self.text
    }

    /// Draws a new text at the same place, because the user can write it now.
    pub fn set_text(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        if self.text != text {
            self.text = text;
            self.draw(cx);
        }
    }

    pub fn is_source(&self) -> bool {
        self.as_source
    }

    pub fn show_source(&mut self, as_source: bool, cx: &mut Context<Self>) {
        self.as_source = as_source;
        cx.notify();
    }

    fn draw(&mut self, cx: &mut Context<Self>) {
        let (text, style) = (self.text.clone(), self.style.clone());
        let work = cx.background_executor().spawn(async move { PAINTER.draw(&text, &style) });
        self._drawing = cx.spawn(async move |this, cx| {
            let state = match work.await {
                Ok(drawing) => State::Ready(Arc::new(drawing)),
                Err(fault) => State::Failed(Arc::new(fault)),
            };
            let _ = this.update(cx, |this, cx| {
                this.state = state;
                this.painting = None;
                if let Some(shown) = this.shown.take() {
                    cx.drop_image(shown.image, None);
                }
                cx.notify();
            });
        });
    }

    fn fit(&self, drawing: &Drawing) -> Place {
        let (wide, tall) = (f32::from(self.page.size.width), f32::from(self.page.size.height));
        let room = |page: f32, length: f32| (page - 2. * MARGIN).max(1.) / length;
        let zoom = room(wide, drawing.width()).min(room(tall, drawing.height())).clamp(SMALLEST / 10., 1.);
        Place { zoom, left: (wide - drawing.width() * zoom) / 2., top: (tall - drawing.height() * zoom) / 2. }
    }

    fn place(&self) -> Option<Place> {
        match &self.state {
            State::Ready(drawing) => Some(self.place.unwrap_or_else(|| self.fit(drawing))),
            _ => None,
        }
    }

    /// The point of the drawing below `at` stays there.
    fn zoom(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(place) = self.place() else { return };
        let zoom = (place.zoom * by).clamp(SMALLEST.min(place.zoom), LARGEST);
        let at = at - self.page.origin;
        let keep = |at: Pixels, start: f32| f32::from(at) - (f32::from(at) - start) * zoom / place.zoom;
        self.place = Some(Place { zoom, left: keep(at.x, place.left), top: keep(at.y, place.top) });
        cx.notify();
    }

    fn step(&mut self, by: f32, cx: &mut Context<Self>) {
        self.zoom(by, self.page.center(), cx);
    }

    fn fit_page(&mut self, cx: &mut Context<Self>) {
        self.place = None;
        cx.notify();
    }

    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        match event.delta {
            ScrollDelta::Lines(lines) => self.zoom(STEP.powf(lines.y.clamp(-3., 3.)), event.position, cx),
            // A touchpad moves the page with two fingers.
            ScrollDelta::Pixels(moved) if event.modifiers.secondary(cx) => {
                self.zoom((f32::from(moved.y) * 0.01).exp(), event.position, cx);
            }
            ScrollDelta::Pixels(moved) => self.shift(moved, cx),
        }
    }

    fn shift(&mut self, by: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(Place { zoom, left, top }) = self.place() else { return };
        self.place = Some(Place { zoom, left: left + f32::from(by.x), top: top + f32::from(by.y) });
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.as_source || event.keystroke.modifiers.modified() && !event.keystroke.modifiers.shift {
            return;
        }
        match event.keystroke.key.as_str() {
            "0" => self.fit_page(cx),
            "+" | "=" => self.step(STEP, cx),
            "-" => self.step(1. / STEP, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The part of the drawing that a picture must have for this place, in the pixels of the screen.
    fn part(&self, drawing: &Drawing, place: Place, scale: f32, around: f32) -> Part {
        let Size { width, height } = self.page.size;
        let side = |page: f32, start: f32, length: f32| {
            let first = (-start - page * around).max(0.) * scale;
            let last = ((page - start + page * around) * scale).min(length * place.zoom * scale);
            (first.floor(), (last - first.floor()).ceil().max(1.) as u32)
        };
        let (left, width) = side(f32::from(width), place.left, drawing.width());
        let (top, height) = side(f32::from(height), place.top, drawing.height());
        Part { scale: place.zoom * scale, left, top, width, height }
    }

    /// Asks for a picture if the one on the screen misses a part of the page.
    fn prepare(&mut self, page: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            // The scale in the bar comes from the size of the page.
            cx.defer(|cx| cx.refresh_windows());
        }
        let (State::Ready(drawing), Some(place)) = (&self.state, self.place()) else { return };
        let seen = self.part(drawing, place, scale, 0.);
        if self.painting.is_some() || self.shown.as_ref().is_some_and(|shown| covers(&shown.part, &seen)) {
            return;
        }
        let (drawing, part) = (drawing.clone(), self.part(drawing, place, scale, AROUND));
        let work = cx.background_executor().spawn(async move { drawing.picture(part).and_then(image_of) });
        self.painting = Some(cx.spawn(async move |this, cx| {
            let image = work.await;
            let _ = this.update(cx, |this, cx| {
                this.painting = None;
                let Some((image, _)) = image else { return };
                if let Some(before) = this.shown.replace(Shown { image, part }) {
                    cx.drop_image(before.image, None);
                }
                cx.notify();
            });
        }));
    }

    fn paint(&self, window: &mut Window) {
        let (Some(shown), Some(place)) = (&self.shown, self.place()) else { return };
        // The picture of another scale stands in until the sharp one is ready.
        let ratio = place.zoom / shown.part.scale;
        let origin = point(px(place.left + shown.part.left * ratio), px(place.top + shown.part.top * ratio));
        let area = size(px(shown.part.width as f32 * ratio), px(shown.part.height as f32 * ratio));
        let bounds = Bounds::new(self.page.origin + origin, area);
        let _ = window.paint_image(bounds, bounds, Default::default(), shown.image.clone(), 0, false);
    }

    fn bar(&self, zoom: f32, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let button = |id: &'static str, glyph: Icon, name: &'static str| Button::icon(id, glyph, name).small();
        div().absolute().bottom(px(16.)).left_0().right_0().flex().justify_center().child(
            div()
                .occlude()
                .row()
                .gap(px(2.))
                .p(px(3.))
                .rounded(px(9.))
                .bg(c.raised)
                .border_1()
                .border_color(c.line_strong)
                .child(
                    button("zoom-out", Icon::Minus, "Zoom out")
                        .on_click(cx.listener(|this, _, _, cx| this.step(1. / STEP, cx))),
                )
                .child(
                    div()
                        .w(px(48.))
                        .flex()
                        .justify_center()
                        .type_small()
                        .text_color(c.text_soft)
                        .child(format!("{:.0} %", zoom * 100.)),
                )
                .child(
                    button("zoom-in", Icon::Plus, "Zoom in")
                        .on_click(cx.listener(|this, _, _, cx| this.step(STEP, cx))),
                )
                .child(
                    Button::new("zoom-fit", "Fit")
                        .small()
                        .quiet()
                        .key("0")
                        .on_click(cx.listener(|this, _, _, cx| this.fit_page(cx))),
                ),
        )
    }

    fn source(&self, foot: Option<SharedString>, cx: &App) -> Stateful<Div> {
        let head = code::line("mermaid".into(), cx);
        let code = code::plain(head, self.text.clone(), foot, cx);
        div().id("diagram-source").size_full().overflow_y_scroll().p(px(24.)).child(code)
    }
}

/// `shown` has all of `seen` at its scale.
fn covers(shown: &Part, seen: &Part) -> bool {
    let inside = |start: f32, length: u32, from: f32, wanted: u32| {
        start <= from && start + length as f32 >= from + wanted as f32 - 1.
    };
    (shown.scale - seen.scale).abs() < f32::EPSILON * 8.
        && inside(shown.left, shown.width, seen.left, seen.width)
        && inside(shown.top, shown.height, seen.top, seen.height)
}

impl Focusable for DiagramView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for DiagramView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div()
            .id("diagram-page")
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full();
        if let State::Failed(fault) = &self.state {
            return page.child(self.source(Some(why(fault).into()), cx));
        }
        if self.as_source {
            return page.child(self.source(None, cx));
        }
        let view = cx.entity();
        let drawing = canvas(
            {
                let view = view.clone();
                move |bounds, window, cx| {
                    let scale = window.scale_factor();
                    view.update(cx, |this, cx| this.prepare(bounds, scale, cx));
                }
            },
            move |_, (), window, cx| view.update(cx, |this, _| this.paint(window)),
        );
        let bar = self.place().map(|place| self.bar(place.zoom, cx));
        page.relative()
            .overflow_hidden()
            .map(|el| if self.drag.is_some() { el.cursor_grabbing() } else { el.cursor_grab() })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.drag = this.place().map(|place| (event.position, place));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let Some((start, place)) = this.drag else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    this.drag = None;
                } else {
                    this.place = Some(place);
                    this.shift(event.position - start, cx);
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::drop_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::drop_drag))
            .on_scroll(cx.listener(Self::wheel))
            .child(drawing.size_full())
            .children(bar)
    }
}

impl DiagramView {
    fn drop_drag(&mut self, _: &gpui_kit::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(scale: f32, left: f32, width: u32) -> Part {
        Part { scale, left, top: 0., width, height: 100 }
    }

    #[test]
    fn a_picture_serves_the_places_that_it_covers() {
        let shown = part(2., 100., 400);
        assert!(covers(&shown, &part(2., 100., 400)));
        assert!(covers(&shown, &part(2., 200., 300)));
        assert!(!covers(&shown, &part(2., 90., 300)), "the left edge is missing");
        assert!(!covers(&shown, &part(2., 200., 400)), "the right edge is missing");
        assert!(!covers(&shown, &part(1., 200., 100)), "another scale is not sharp");
    }
}
