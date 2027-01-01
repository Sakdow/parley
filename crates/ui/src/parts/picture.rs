//! An image of the disk or a drawing in memory, that the user looks at: it fits its place, or it scrolls at its real
//! size. A film moves only while the window draws it.

mod copy;
mod letters;
mod load;
mod svg;
mod viewer;

pub use copy::SystemClipboard;
pub(crate) use load::{UserPicture, level as picture_level, open as open_picture, pixels as picture_pixels};
pub use svg::SafeSvg;
pub use viewer::PictureViewer;

use crate::{Layout as _, Tokens as _, Type as _, motion};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Context, Corners, CursorStyle, DispatchPhase, Div, Entity, EventEmitter,
    Hitbox, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage,
    ScrollDelta, ScrollEvent, ScrollHandle, SharedString, Size, Task, TestSupportExt as _, WeakEntity, Window,
    accesskit::Role, canvas, checkerboard, component::scroll::Scrollbar, div, fill, point, prelude::*, px, size,
};
use load::{Film, Loaded};
use std::{
    cell::Cell,
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// The room around the image.
const MARGIN: f32 = 20.;
const RADIUS: f32 = 4.;
/// The side of a square of the board behind a clear image, and how much it shows.
const SQUARE: f32 = 8.;
const BOARD: f32 = 0.6;
/// The line under a picture.
const LINE: f32 = 32.;
/// The tallest that a picture gets among the lines of a page, and the least room for a wide one at its real size.
const TALLEST: f32 = 420.;
const LEAST: f32 = 240.;
/// The zoom of a viewer, and what one step of the wheel or of a key multiplies.
const SMALLEST: f32 = 0.05;
const LARGEST: f32 = 16.;
const STEP: f32 = 1.25;
/// The pixels of a touchpad that make one step of the wheel.
const STEP_PIXELS: f32 = 50.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PictureSource {
    /// `version` changes when the bytes of the file change.
    File { path: Arc<Path>, version: SharedString },
    /// The text of a drawing.
    Svg(SharedString),
}

/// The picture is ready, it is broken, or its zoom is not the same.
pub struct PictureChanged;

/// What the mouse does on a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PictureMouse {
    /// A click switches between the fit size and the real size.
    #[default]
    Click,
    /// A click opens the picture somewhere else, for example in a viewer. Set it with [`Picture::on_open`].
    Open,
    /// The wheel zooms around the pointer, a drag moves the image, and a double click switches the two sizes.
    Viewer,
}

/// Where a drag started: the pointer and the offset of the scroll.
type Opens = Rc<dyn Fn(&mut Window, &mut App)>;
type Drag = Rc<Cell<Option<(Point<Pixels>, Point<Pixels>)>>>;

pub struct Picture {
    name: SharedString,
    source: Option<PictureSource>,
    /// The size that the user knows, if the source is a smaller copy.
    real: Option<Size<Pixels>>,
    margin: f32,
    shown: Option<Shown>,
    is_broken: bool,
    handling: PictureMouse,
    /// The part of its real size that the image shows. `None` fits it in its place.
    zoom: Option<f32>,
    /// The part of its real size that the image keeps when it fits, as the last frame measured it.
    fitted: Rc<Cell<f32>>,
    drag: Drag,
    opens: Option<Opens>,
    is_larger: bool,
    /// The pixels are not those of the source. The next frame reads it, so a picture that nobody sees costs nothing.
    is_stale: bool,
    /// The scale of the screen that the pixels are for.
    scale: f32,
    scroll: ScrollHandle,
    /// Where the last frame drew the image.
    at: Rc<Cell<Bounds<Pixels>>>,
    reading: Task<()>,
    turning: Option<Task<()>>,
}

struct Shown {
    image: Arc<RenderImage>,
    size: Size<Pixels>,
    is_clear: bool,
    is_drawing: bool,
    film: Option<Film>,
    /// When this frame of the film came, and how long it stays.
    since: Instant,
    pause: Duration,
}

impl EventEmitter<PictureChanged> for Picture {}

impl Picture {
    pub fn new(name: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| this.drop_pixels(cx)).detach();
        Self {
            name: name.into(),
            source: None,
            real: None,
            margin: MARGIN,
            shown: None,
            is_broken: false,
            handling: PictureMouse::Click,
            zoom: None,
            fitted: Rc::new(Cell::new(1.)),
            drag: Rc::default(),
            opens: None,
            is_larger: false,
            is_stale: false,
            scale: 1.,
            scroll: ScrollHandle::new(),
            at: Rc::default(),
            reading: Task::ready(()),
            turning: None,
        }
    }

    /// The place around the picture makes the margin.
    pub fn without_margin(mut self) -> Self {
        self.margin = 0.;
        self
    }

    pub fn mouse(mut self, handling: PictureMouse) -> Self {
        self.handling = handling;
        self
    }

    /// A click opens the picture with `open`.
    pub fn on_open(mut self, open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.handling = PictureMouse::Open;
        self.opens = Some(Rc::new(open));
        self
    }

    /// The last image stays until the new one is ready. `real` is the size to show, if the source is a smaller copy.
    pub fn show(&mut self, source: PictureSource, real: Option<(u32, u32)>, cx: &mut Context<Self>) {
        if self.source.as_ref() == Some(&source) {
            return;
        }
        self.source = Some(source);
        self.real = real.map(|(width, height)| size(px(width as f32), px(height as f32)));
        self.is_stale = true;
        self.is_broken = false;
        cx.notify();
    }

    /// Gives back the memory. The next frame that draws the picture reads it again.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        self.is_stale = self.source.is_some();
        self.reading = Task::ready(());
        self.drop_pixels(cx);
        cx.notify();
    }

    fn drop_pixels(&mut self, cx: &mut App) {
        self.turning = None;
        if let Some(shown) = self.shown.take() {
            cx.drop_image(shown.image, None);
        }
    }

    /// The source is not an image that this program reads.
    pub fn is_broken(&self) -> bool {
        self.is_broken
    }

    /// The pixels are in the memory.
    pub fn is_ready(&self) -> bool {
        self.shown.is_some()
    }

    /// The image has its real size or the zoom of the user, and it can scroll. Else it fits its place.
    pub fn is_full(&self) -> bool {
        self.zoom.is_some()
    }

    /// The part of its real size that the image shows: 1 at its real size.
    pub fn zoom(&self) -> f32 {
        self.zoom.unwrap_or_else(|| self.fitted.get())
    }

    /// The place is too small for the real size, so the two sizes differ.
    pub fn is_larger(&self) -> bool {
        self.is_larger
    }

    pub fn set_full(&mut self, is_full: bool, cx: &mut Context<Self>) {
        self.set_zoom(is_full.then_some(1.), cx);
    }

    /// `None` fits the image in its place. The part of the image in the middle of the place stays there.
    pub fn set_zoom(&mut self, zoom: Option<f32>, cx: &mut Context<Self>) {
        let middle = self.scroll.bounds().center();
        self.zoom_at(zoom, middle, self.part_under(middle), cx);
    }

    /// Zooms in for a positive count of steps, and out for a negative one, around the middle of the place.
    pub fn step(&mut self, steps: f32, cx: &mut Context<Self>) {
        self.zoom_by(STEP.powf(steps), None, cx);
    }

    /// Multiplies the zoom `by`, around the point `to` of the window, or else around the middle of the place.
    fn zoom_by(&mut self, by: f32, to: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let to = to.unwrap_or_else(|| self.scroll.bounds().center());
        let zoom = (self.zoom() * by).clamp(SMALLEST, LARGEST);
        self.zoom_at(Some(zoom), to, self.part_under(to), cx);
    }

    /// The part of the image under a point of the window, from 0 to 1 on each side.
    fn part_under(&self, to: Point<Pixels>) -> Point<f32> {
        let at = self.at.get();
        let part = |by: Pixels, side: Pixels| (by / side.max(px(1.))).clamp(0., 1.);
        point(part(to.x - at.origin.x, at.size.width), part(to.y - at.origin.y, at.size.height))
    }

    /// The part `of` the image, from 0 to 1, comes under the point `to` of the window.
    fn zoom_at(&mut self, zoom: Option<f32>, to: Point<Pixels>, of: Point<f32>, cx: &mut Context<Self>) {
        let room = self.scroll.bounds();
        let offset = self.shown.as_ref().zip(zoom).map(|(shown, zoom)| {
            let own = scaled(shown.size, zoom);
            let page = page(room.size, own, self.margin);
            let at = to - room.origin - centered(page, own);
            let at = point(at.x - own.width * of.x, at.y - own.height * of.y);
            let least = room.size - page;
            point(at.x.clamp(least.width, Pixels::ZERO), at.y.clamp(least.height, Pixels::ZERO))
        });
        self.scroll.set_offset(offset.unwrap_or_default());
        self.zoom = zoom;
        cx.emit(PictureChanged);
        cx.notify();
    }

    /// The real size around the point `to`, or the fit size.
    fn switch(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) {
        let zoom = if self.zoom.is_some() { None } else { Some(1.) };
        self.zoom_at(zoom, to, self.part_under(to), cx);
    }

    /// Moves the image under its place, as far as its edges.
    fn move_to(&mut self, offset: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let room = self.scroll.bounds().size;
        let least = room - page(room, scaled(shown.size, self.zoom()), self.margin);
        self.scroll
            .set_offset(point(offset.x.clamp(least.width, Pixels::ZERO), offset.y.clamp(least.height, Pixels::ZERO)));
        cx.notify();
    }

    fn click(&mut self, event: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (at, to) = (self.at.get(), event.position());
        if self.is_larger && at.contains(&to) {
            self.switch(to, cx);
        }
    }

    fn read(&mut self, scale: f32, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else { return };
        self.scale = scale;
        self.is_stale = false;
        let loaded = cx.background_spawn(async move { load::open(&source, scale) });
        self.reading = cx.spawn(async move |this, cx| {
            let loaded = loaded.await;
            let _ = this.update(cx, |this, cx| this.put(loaded, cx));
        });
    }

    fn put(&mut self, loaded: anyhow::Result<Loaded>, cx: &mut Context<Self>) {
        self.drop_pixels(cx);
        self.is_broken = loaded.is_err();
        match loaded {
            Ok(Loaded { image, size, is_clear, is_drawing, film, pause }) => {
                let size = self.real.unwrap_or(size);
                let since = cx.background_executor().now();
                self.shown = Some(Shown { image, size, is_clear, is_drawing, film, since, pause });
            }
            Err(error) => tracing::info!(%error, "an image is not readable"),
        }
        cx.emit(PictureChanged);
        cx.notify();
    }

    /// Prepares the next frame of the film, only when the window draws this one. A picture that nobody sees stops.
    fn play(&mut self, cx: &mut Context<Self>) {
        if self.turning.is_some() || motion::is_still(cx) {
            return;
        }
        let Some(shown) = &mut self.shown else { return };
        let Some(mut film) = shown.film.take() else { return };
        let executor = cx.background_executor();
        let left = shown.pause.saturating_sub(executor.now().saturating_duration_since(shown.since));
        let timer = executor.timer(left);
        let next = cx.background_spawn(async move {
            let next = film.advance().map(|(pixels, pause)| (Arc::new(load::with_levels(pixels)), pause));
            (film, next)
        });
        self.turning = Some(cx.spawn(async move |this, cx| {
            let (film, next) = next.await;
            timer.await;
            let Some((image, pause)) = next else { return };
            let _ = this.update(cx, |this, cx| this.turn(film, image, pause, cx));
        }));
    }

    fn turn(&mut self, film: Film, image: Arc<RenderImage>, pause: Duration, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.shown else { return };
        shown.film = Some(film);
        shown.pause = pause;
        shown.since = cx.background_executor().now();
        let last = std::mem::replace(&mut shown.image, image);
        cx.drop_image(last, None);
        self.turning = None;
        cx.notify();
    }
}

/// The room that the image and its margin take when they scroll.
fn page(room: Size<Pixels>, image: Size<Pixels>, margin: f32) -> Size<Pixels> {
    let margin = px(margin * 2.);
    size(room.width.max(image.width + margin), room.height.max(image.height + margin))
}

fn scaled(own: Size<Pixels>, zoom: f32) -> Size<Pixels> {
    size(own.width * zoom, own.height * zoom)
}

fn centered(page: Size<Pixels>, image: Size<Pixels>) -> Point<Pixels> {
    point((page.width - image.width) / 2., (page.height - image.height) / 2.)
}

/// How much of its size an image keeps in this room. Never more than all of it.
fn fit(room: Size<Pixels>, image: Size<Pixels>, margin: f32) -> f32 {
    let margin = px(margin * 2.);
    let by = |room: Pixels, image: Pixels| (room - margin).max(px(1.)) / image.max(px(1.));
    by(room.width, image.width).min(by(room.height, image.height)).min(1.)
}

impl Render for Picture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let is_drawing = self.shown.as_ref().is_some_and(|shown| shown.is_drawing);
        if self.is_stale || (is_drawing && self.scale != scale) {
            self.read(scale, cx);
        }
        self.play(cx);
        let c = *cx.colors();
        let area = div()
            .id("picture")
            .test_support()
            .role(Role::Image)
            .aria_label(self.name.clone())
            .size_full()
            .overflow_scroll()
            .track_scroll(&self.scroll);
        let Some(shown) = &self.shown else {
            let wait = div().size_full().flex().items_center().justify_center().type_small().text_color(c.text_faint);
            return area.when(!self.is_broken && self.source.is_some(), |el| {
                el.child(motion::late(wait.child("Loading…"), "picture-wait", cx))
            });
        };
        let (image, own, is_clear, zoom) = (shown.image.clone(), shown.size, shown.is_clear, self.zoom);
        let (margin, handling, fitted, drag) = (self.margin, self.handling, self.fitted.clone(), self.drag.clone());
        let (this, scroll, last, was_larger) = (cx.weak_entity(), self.scroll.clone(), self.at.clone(), self.is_larger);
        let (picture, room_of) = (this.clone(), self.scroll.clone());
        let place = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let room = scroll.bounds();
            let part = fit(room.size, own, margin);
            fitted.set(part);
            let is_larger = part < 1.;
            if is_larger != was_larger {
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.is_larger = is_larger;
                        cx.emit(PictureChanged);
                        cx.notify();
                    });
                });
            }
            let shown = scaled(own, zoom.unwrap_or(part));
            let at = Bounds::new(bounds.origin + centered(bounds.size, shown), shown);
            last.set(at);
            let hitbox = match handling {
                PictureMouse::Click => is_larger.then(|| window.insert_hitbox(at, HitboxBehavior::Normal)),
                PictureMouse::Open => Some(window.insert_hitbox(at, HitboxBehavior::Normal)),
                PictureMouse::Viewer => Some(window.insert_hitbox(room, HitboxBehavior::Normal)),
            };
            let can_move =
                shown.width + px(margin * 2.) > room.size.width || shown.height + px(margin * 2.) > room.size.height;
            (at, hitbox, can_move)
        };
        // The pattern counts the pixels of the screen.
        let board = checkerboard(c.pane.blend(c.hover.opacity(BOARD)), SQUARE * scale);
        let paint = move |_: Bounds<Pixels>,
                          (at, hitbox, can_move): (Bounds<Pixels>, Option<Hitbox>, bool),
                          window: &mut Window,
                          _: &mut App| {
            if let Some(hitbox) = hitbox {
                let cursor = match handling {
                    PictureMouse::Viewer if drag.get().is_some() => Some(CursorStyle::ClosedHand),
                    PictureMouse::Viewer if can_move => Some(CursorStyle::OpenHand),
                    PictureMouse::Viewer => None,
                    PictureMouse::Click | PictureMouse::Open => Some(CursorStyle::PointingHand),
                };
                if let Some(cursor) = cursor {
                    window.set_cursor_style(cursor, &hitbox);
                }
                if handling == PictureMouse::Viewer {
                    listen(&hitbox, &picture, &room_of, &drag, window);
                }
            }
            if is_clear {
                window.paint_quad(fill(at, c.pane).corner_radii(px(RADIUS)));
                window.paint_quad(fill(at, board).corner_radii(px(RADIUS)));
            }
            let level = load::level(&image, f32::from(at.size.width) * scale);
            if let Err(error) = window.paint_image(at, at, Corners::all(px(RADIUS)), image, level, false) {
                tracing::debug!(%error, "an image was not painted");
            }
        };
        let page = canvas(place, paint).flex_none().size_full();
        let page = page.when_some(zoom, |el, zoom| {
            let own = scaled(own, zoom);
            el.min_w(own.width + px(margin * 2.)).min_h(own.height + px(margin * 2.))
        });
        let area = match (handling, self.opens.clone()) {
            (PictureMouse::Click, _) => area.on_click(cx.listener(Self::click)),
            (PictureMouse::Open, Some(open)) => area.on_click(move |_, window, cx| open(window, cx)),
            _ => area,
        };
        area.child(page)
    }
}

/// A picture over what the user reads of it, for example its format and its size.
pub fn picture_page(
    picture: &Entity<Picture>,
    facts: impl IntoIterator<Item = impl Into<SharedString>>,
    cx: &App,
) -> AnyElement {
    let area = div().relative().flex_1().min_h_0().child(picture.clone()).children(bars(picture.read(cx)));
    div().col().size_full().child(area).child(line_of(facts, cx)).into_any_element()
}

/// A picture among the lines of a page. It takes the width of the page, and its height follows its size, so nothing
/// moves when its pixels come. Make it with [`Picture::without_margin`].
pub fn picture_block(
    picture: &Entity<Picture>,
    facts: impl IntoIterator<Item = impl Into<SharedString>>,
    cx: &App,
) -> AnyElement {
    let (c, view) = (*cx.colors(), picture.read(cx));
    let own = view.real.or_else(|| view.shown.as_ref().map(|shown| shown.size));
    let area = div().relative().w_full().child(picture.clone()).children(bars(view));
    let area = match own {
        Some(own) => {
            let tallest = own.height.min(px(TALLEST));
            let shape = own.width.max(px(1.)) / own.height.max(px(1.));
            area.aspect_ratio(shape).max_h(tallest).when(view.is_full(), |el| el.min_h(tallest.min(px(LEAST))))
        }
        None => area.h(px(LINE)),
    };
    div()
        .col()
        .w_full()
        .bg(c.window)
        .rounded(px(8.))
        .overflow_hidden()
        .child(div().p(px(10.)).child(area))
        .child(line_of(facts, cx))
        .into_any_element()
}

fn bars(view: &Picture) -> Option<Div> {
    let is_scrolling = view.zoom.is_some_and(|zoom| zoom > view.fitted.get());
    is_scrolling.then(|| div().absolute().top_0().left_0().size_full().child(Scrollbar::new(&view.scroll)))
}

/// The wheel zooms around the pointer, a drag moves the image, and a double click switches the fit size and the
/// real size. The wheel comes first, so the place does not scroll.
fn listen(hitbox: &Hitbox, picture: &WeakEntity<Picture>, scroll: &ScrollHandle, drag: &Drag, window: &mut Window) {
    let (over, this) = (hitbox.clone(), picture.clone());
    window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || !over.is_hovered(window) {
            return;
        }
        let steps = match event.delta {
            ScrollDelta::Lines(lines) => lines.y.clamp(-3., 3.),
            ScrollDelta::Pixels(moved) => f32::from(moved.y) / STEP_PIXELS,
        };
        let to = event.position;
        let _ = this.update(cx, |picture, cx| picture.zoom_by(STEP.powf(steps), Some(to), cx));
        cx.stop_propagation();
    });
    let (over, this, scroll, grab) = (hitbox.clone(), picture.clone(), scroll.clone(), drag.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || event.button != MouseButton::Left || !over.is_hovered(window) {
            return;
        }
        if event.click_count == 2 {
            let to = event.position;
            let _ = this.update(cx, |picture, cx| picture.switch(to, cx));
        } else {
            grab.set(Some((event.position, scroll.offset())));
        }
        window.refresh();
    });
    let (this, grab) = (picture.clone(), drag.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        let Some((from, offset)) = grab.get() else { return };
        if phase != DispatchPhase::Bubble {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            grab.set(None);
            window.refresh();
            return;
        }
        let to = offset + (event.position - from);
        let _ = this.update(cx, |picture, cx| picture.move_to(to, cx));
    });
    let grab = drag.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && grab.take().is_some() {
            window.refresh();
        }
    });
}

fn line_of(facts: impl IntoIterator<Item = impl Into<SharedString>>, cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    div()
        .id("picture-facts")
        .test_support()
        .row()
        .flex_none()
        .gap(px(18.))
        .h(px(LINE))
        .px(px(14.))
        .border_t_1()
        .border_color(c.line)
        .type_small()
        .text_color(c.text_faint)
        .children(facts.into_iter().map(Into::into))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Look;
    use gif::{Encoder, Frame, Repeat};
    use gpui_kit::{TestAppContext, VisualTestContext};

    const PACE: Duration = Duration::from_millis(50);

    struct Page {
        picture: Entity<Picture>,
        is_open: bool,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().children(self.is_open.then(|| self.picture.clone()))
        }
    }

    /// Three colors, one after the other, without an end.
    fn film() -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 2, 2, &[]).unwrap();
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for color in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]] {
            let mut pixels = color.repeat(4);
            encoder.write_frame(&Frame { delay: 5, ..Frame::from_rgba(2, 2, &mut pixels) }).unwrap();
        }
        drop(encoder);
        bytes
    }

    /// The first bytes of the frame on the screen: blue, green and red.
    fn color(picture: &Entity<Picture>, cx: &mut VisualTestContext) -> Option<[u8; 3]> {
        picture.read_with(cx, |picture, _| {
            let shown = picture.shown.as_ref()?;
            shown.image.as_bytes(0)?.first_chunk().copied()
        })
    }

    fn after(time: Duration, cx: &mut VisualTestContext) {
        cx.executor().advance_clock(time);
        cx.run_until_parked();
    }

    #[test]
    fn a_film_moves_at_its_pace_and_only_while_it_shows() {
        const RED: Option<[u8; 3]> = Some([0, 0, 255]);
        const GREEN: Option<[u8; 3]> = Some([0, 255, 0]);
        const BLUE: Option<[u8; 3]> = Some([255, 0, 0]);
        let place = tempfile::tempdir().unwrap();
        let path: Arc<Path> = place.path().join("film.gif").into();
        std::fs::write(&path, film()).unwrap();
        let mut cx = TestAppContext::single();
        let look = Look { still: true, ..Look::default() };
        cx.update(|cx| crate::init(look, cx)).unwrap();
        let (page, cx) = cx.add_window_view(|_, cx| {
            let picture = cx.new(|cx| Picture::new("film.gif", cx));
            Page { picture, is_open: true }
        });
        let picture = page.read_with(cx, |page, _| page.picture.clone());
        assert_eq!(color(&picture, cx), None);
        let source = PictureSource::File { path, version: "1".into() };
        picture.update(cx, |picture, cx| picture.show(source, None, cx));
        cx.run_until_parked();
        after(PACE * 5, cx);
        assert_eq!(color(&picture, cx), RED, "the user asks for less motion");

        cx.update(|_, cx| Look { still: false, ..look }.apply(cx));
        cx.run_until_parked();
        assert_eq!(color(&picture, cx), GREEN, "the time of the first frame is over");
        let mut seen = Vec::new();
        for _ in 0..5 {
            after(PACE, cx);
            seen.push(color(&picture, cx));
        }
        assert_eq!(seen, [BLUE, RED, GREEN, BLUE, RED]);
        after(PACE / 2, cx);
        assert_eq!(color(&picture, cx), RED, "a frame keeps its time");

        page.update(cx, |page, cx| {
            page.is_open = false;
            cx.notify();
        });
        cx.run_until_parked();
        after(PACE, cx);
        let last = color(&picture, cx);
        for _ in 0..4 {
            after(PACE, cx);
            assert_eq!(color(&picture, cx), last, "nobody sees it");
        }

        picture.update(cx, |picture, cx| picture.rest(cx));
        after(PACE, cx);
        assert_eq!(color(&picture, cx), None, "the memory is free");
        page.update(cx, |page, cx| {
            page.is_open = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(color(&picture, cx), RED, "it reads the file again");
    }

    #[test]
    fn the_pixels_leave_with_the_view() {
        let mut cx = TestAppContext::single();
        cx.update(|cx| crate::init(Look::default(), cx)).unwrap();
        let (page, cx) = cx.add_window_view(|_, cx| {
            let picture = cx.new(|cx| Picture::new("a.svg", cx));
            Page { picture, is_open: true }
        });
        let picture = page.read_with(cx, |page, _| page.picture.clone());
        let text = r#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"/>"#;
        picture.update(cx, |picture, cx| picture.show(PictureSource::Svg(text.into()), None, cx));
        cx.run_until_parked();
        let image = picture.read_with(cx, |picture, _| Arc::downgrade(&picture.shown.as_ref().unwrap().image));
        page.update(cx, |page, cx| {
            page.picture = cx.new(|cx| Picture::new("b.svg", cx));
            cx.notify();
        });
        drop(picture);
        cx.run_until_parked();
        // The window keeps an image until it has drawn a frame without it.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(image.upgrade().is_none());
    }

    #[test]
    fn an_image_is_never_larger_than_its_real_size() {
        let side = |width: f32, height: f32| size(px(width), px(height));
        assert_eq!(fit(side(540., 440.), side(1000., 400.), 20.), 0.5);
        assert_eq!(fit(side(540., 440.), side(500., 800.), 20.), 0.5);
        assert_eq!(fit(side(540., 440.), side(500., 400.), 20.), 1.);
        assert_eq!(fit(side(540., 440.), side(16., 16.), 20.), 1.);
        assert!(fit(side(10., 10.), side(500., 400.), 20.) > 0.);
        assert_eq!(fit(side(500., 440.), side(1000., 400.), 0.), 0.5);
        let page = page(side(540., 440.), side(1000., 100.), 20.);
        assert_eq!((page, centered(page, side(1000., 100.))), (side(1040., 440.), point(px(20.), px(170.))));
    }
}
