//! A drawing of points in a page. It has a view of its own, so a frame of its motion renders this view and the views
//! around it, and no page beside it.

use super::Bitmap;
use crate::{Design, Edition, Palette, motion};
use gpui_kit::{
    AnyView, App, Bounds, Context, Corners, DispatchPhase, ElementId, Entity, MouseExitEvent, MouseMoveEvent, Pixels,
    Point, RenderImage, SharedString, Task, TestSupportExt as _, Window, canvas, div, prelude::*, px,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// The motions of a page share these steps, so that many of them ask for one frame.
const STEP: Duration = Duration::from_micros(16_667);
/// A window that comes back after a pause goes on from where it was.
const LONGEST: f32 = 0.1;

/// When a drawing wants its next picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Nothing moves until the facts change.
    Still,
    /// At the next frame of the screen, for a short move.
    Frame,
    /// After this time, for a motion that lasts.
    After(Duration),
}

impl Next {
    /// About 60 pictures a second.
    pub const SMOOTH: Self = Self::After(STEP);
    /// About 30 pictures a second, for a small sign that can stay for minutes.
    pub const CALM: Self = Self::After(Duration::from_micros(33_333));

    /// The one that comes first.
    pub fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Still, next) | (next, Self::Still) => next,
            (Self::Frame, _) | (_, Self::Frame) => Self::Frame,
            (Self::After(one), Self::After(two)) => Self::After(one.min(two)),
        }
    }
}

/// What a drawing knows of its moment.
#[derive(Clone, Copy)]
pub struct Now {
    /// The seconds since the drawing came on the page. They stop while the window rests.
    pub t: f32,
    /// The seconds since the picture before.
    pub dt: f32,
    /// The drawing gives its last picture at once: the system asks for less motion, or the user is in another window.
    pub still: bool,
    /// The user is in another window, so a loop can keep its place.
    pub away: bool,
    pub dark: bool,
    pub colors: Palette,
    pub edition: Edition,
    /// The mouse, in points from the top left of the drawing. Only for a drawing that follows it.
    pub mouse: Option<(f32, f32)>,
    /// The mouse is over the drawing. Only for a drawing that wants to know it.
    pub hover: bool,
}

/// A drawing of points. `Facts` is what the page says of it. The rest is its own.
pub trait Drawn: 'static {
    type Facts: Clone + PartialEq + 'static;
    /// The drawing looks at the mouse.
    const FOLLOWS: bool = false;
    /// The drawing changes under the mouse.
    const HOVERS: bool = false;
    /// The motion goes on in a window that the user does not use, because it says that something works.
    const ALWAYS: bool = false;
    /// The drawing shows a real time that goes on when nobody looks, such as the time to undo something.
    const TIMED: bool = false;

    fn new(facts: &Self::Facts) -> Self;
    /// The width and the height, in points.
    fn size(facts: &Self::Facts) -> (usize, usize);
    /// Draws the picture of this moment on an empty surface.
    fn draw(&mut self, facts: &Self::Facts, now: &Now, out: &mut Bitmap) -> Next;
}

struct View<D: Drawn> {
    drawn: D,
    facts: D::Facts,
    clock: Clock,
    mouse: Option<(f32, f32)>,
    hover: bool,
    corners: Corners<Pixels>,
    picture: Bitmap,
    /// The picture on the graphics card and the density of the screen that it is for.
    shown: Option<(Arc<RenderImage>, f32)>,
    wake: Option<Task<()>>,
}

struct Clock {
    t: f32,
    last: Option<Instant>,
    /// The wait that the drawing asked for.
    wait: f32,
}

impl Clock {
    /// The time of a step, never more than a drawing can jump over. The wait that it asked for counts in full.
    fn tick(&mut self, now: Instant, is_timed: bool) -> f32 {
        let gone = self.last.replace(now).map_or(0., |last| now.duration_since(last).as_secs_f32());
        self.t += if is_timed { gone } else { gone.min(self.wait + LONGEST) };
        gone.min(LONGEST)
    }
}

impl<D: Drawn> View<D> {
    fn new(facts: D::Facts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        if !D::ALWAYS {
            cx.observe_window_activation(window, |_, _, cx| cx.notify()).detach();
        }
        cx.on_release(|view, cx| {
            if let Some((image, _)) = view.shown.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        Self {
            drawn: D::new(&facts),
            facts,
            clock: Clock { t: 0., last: None, wait: 0. },
            mouse: None,
            hover: false,
            corners: Corners::default(),
            picture: Bitmap::default(),
            shown: None,
            wake: None,
        }
    }

    fn advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let look = Design::global(cx).look;
        let away = !D::ALWAYS && !window.is_window_active();
        let now = Now {
            dt: self.clock.tick(cx.background_executor().now(), D::TIMED),
            t: self.clock.t,
            still: away || motion::is_still(cx),
            away,
            dark: look.dark,
            colors: Design::global(cx).palette,
            edition: Edition::of(cx),
            mouse: self.mouse,
            hover: self.hover,
        };
        let (width, height) = D::size(&self.facts);
        let mut picture = Bitmap::default();
        picture.reset(width, height);
        let next = self.drawn.draw(&self.facts, &now, &mut picture);
        let scale = window.scale_factor();
        if picture != self.picture || self.shown.as_ref().is_none_or(|(_, of)| *of != scale) {
            self.picture = picture;
            self.upload(scale, window);
        }
        // A real time goes on step by step without motion, but not in a picture of a test.
        let next = match next {
            _ if D::TIMED && !look.still => next,
            _ if now.still => Next::Still,
            next => next,
        };
        self.clock.wait = if let Next::After(wait) = next { wait.as_secs_f32() } else { 0. };
        match next {
            Next::Still => self.wake = None,
            Next::Frame => window.request_animation_frame(),
            Next::After(wait) => self.sleep(wait, cx),
        }
    }

    fn upload(&mut self, scale: f32, window: &mut Window) {
        let image = card(&self.picture, scale);
        if let Some((old, _)) = self.shown.replace((image, scale))
            && let Err(error) = window.drop_image(old)
        {
            tracing::debug!(%error, "a picture of points stays on the graphics card");
        }
    }

    /// Wakes the drawing at a step that all the drawings share.
    fn sleep(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let now = self.clock.last.unwrap_or_else(|| cx.background_executor().now());
        let start = Beat::global_start(now, cx);
        let due = now.duration_since(start) + wait;
        let steps = (due.as_secs_f64() / STEP.as_secs_f64()).round().max(1.);
        let at = STEP.mul_f64(steps).saturating_sub(now.duration_since(start));
        let timer = cx.background_executor().timer(at);
        self.wake = Some(cx.spawn(async move |view, cx| {
            timer.await;
            let _ = view.update(cx, |_, cx| cx.notify());
        }));
    }
}

/// The picture as the graphics card takes it, for a screen of this density.
pub(super) fn card(picture: &Bitmap, scale: f32) -> Arc<RenderImage> {
    let side = |points: usize| (points as f32 * scale).round().max(1.) as usize;
    let (width, height) = (side(picture.width()), side(picture.height()));
    let pixels = image::RgbaImage::from_raw(width as u32, height as u32, picture.scaled(width, height));
    Arc::new(RenderImage::new(vec![image::Frame::new(pixels.unwrap_or_default())]))
}

/// The nearest whole pixel of the screen.
pub(super) fn grid(at: Point<Pixels>, window: &Window) -> Point<Pixels> {
    let scale = window.scale_factor();
    at.map(|place| px((f32::from(place) * scale).round() / scale))
}

/// The start of the steps that the drawings share.
struct Beat(Instant);

impl gpui_kit::Global for Beat {}

impl Beat {
    fn global_start(now: Instant, cx: &mut App) -> Instant {
        if cx.try_global::<Self>().is_none() {
            cx.set_global(Self(now));
        }
        cx.global::<Self>().0
    }
}

impl<D: Drawn> Render for View<D> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.advance(window, cx);
        let image = self.shown.as_ref().map(|(image, _)| image.clone());
        let (me, corners) = (cx.entity().downgrade(), self.corners);
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if D::FOLLOWS || D::HOVERS {
                let left = me.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, _, _, cx| {
                    let _ = left.update(cx, |view, cx| {
                        if std::mem::take(&mut view.hover) {
                            cx.notify();
                        }
                    });
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let (at, hover) = (event.position - bounds.origin, bounds.contains(&event.position));
                    let _ = me.update(cx, |view, cx| {
                        if D::FOLLOWS {
                            view.mouse = Some((at.x.into(), at.y.into()));
                        }
                        if D::FOLLOWS || view.hover != hover {
                            view.hover = hover;
                            cx.notify();
                        }
                    });
                });
            }
            // On a whole pixel of the screen, so that a page that centers the drawing does not blur it.
            let Some(image) = image else { return };
            let scale = window.scale_factor();
            let size = image.size(0).map(|side| px(side.0 as f32 / scale));
            let bounds = Bounds::new(grid(bounds.origin, window), size);
            if let Err(error) = window.paint_image(bounds, bounds, corners, image, 0, false) {
                tracing::debug!(%error, "a picture of points was not painted");
            }
        };
        canvas(|_, _, _| (), paint).size_full()
    }
}

/// Keeps the view of a drawing. It never notifies, so the page does not render at each picture.
struct Kept<D: Drawn>(Entity<View<D>>);

/// A drawing of points as a part of a page.
#[derive(IntoElement)]
pub struct Points<D: Drawn> {
    id: ElementId,
    facts: D::Facts,
    label: Option<SharedString>,
    corners: Corners<Pixels>,
}

impl<D: Drawn> Points<D> {
    pub fn new(id: impl Into<ElementId>, facts: D::Facts) -> Self {
        Self { id: id.into(), facts, label: None, corners: Corners::default() }
    }

    /// The corners of the picture. A parent with round corners does not cut the picture.
    pub fn corners(mut self, corners: Corners<Pixels>) -> Self {
        self.corners = corners;
        self
    }

    /// What a screen reader says. Without it the drawing is an ornament.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl<D: Drawn> RenderOnce for Points<D> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (width, height) = D::size(&self.facts);
        let first = self.facts.clone();
        let kept = window
            .use_keyed_state(self.id.clone(), cx, |window, cx| Kept(cx.new(|cx| View::<D>::new(first, window, cx))));
        let view = kept.read(cx).0.clone();
        if view.read(cx).facts != self.facts || view.read(cx).corners != self.corners {
            view.update(cx, |view, cx| {
                view.facts = self.facts;
                view.corners = self.corners;
                cx.notify();
            });
        }
        div()
            .id(self.id)
            .test_support()
            .flex_none()
            .w(px(width as f32))
            .h(px(height as f32))
            .when_some(self.label, |el, label| el.role(gpui_kit::accesskit::Role::Image).aria_label(label))
            .child(AnyView::from(view))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Look,
        pixel::{
            Drain, DrainFacts,
            owl::{MarkDrawing, MarkFacts, Mood, Shape},
        },
    };
    use gpui_kit::{TestAppContext, VisualTestContext};

    struct Page<D: Drawn> {
        facts: D::Facts,
    }

    impl<D: Drawn> Render for Page<D> {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(Points::<D>::new("drawing", self.facts.clone()))
        }
    }

    /// A drawing that says how many pictures it made and what it knew of the last one.
    struct Counts;

    #[derive(Clone, PartialEq)]
    struct Seen(std::rc::Rc<std::cell::RefCell<(usize, Option<Now>)>>);

    impl PartialEq for Now {
        fn eq(&self, other: &Self) -> bool {
            self.t == other.t
        }
    }

    impl Drawn for Counts {
        type Facts = Seen;
        const HOVERS: bool = true;

        fn new(_: &Seen) -> Self {
            Self
        }

        fn size(_: &Seen) -> (usize, usize) {
            (40, 20)
        }

        fn draw(&mut self, seen: &Seen, now: &Now, _: &mut Bitmap) -> Next {
            let mut seen = seen.0.borrow_mut();
            *seen = (seen.0 + 1, Some(*now));
            if now.hover { Next::SMOOTH } else { Next::After(Duration::from_secs(5)) }
        }
    }

    fn open<D: Drawn>(facts: D::Facts, cx: &mut TestAppContext) -> &mut VisualTestContext {
        cx.update(|cx| crate::init(Look { still: false, ..Look::default() }, cx)).unwrap();
        let (_, cx) = cx.add_window_view(|_, _| Page::<D> { facts });
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx
    }

    fn after(seconds: f32, cx: &mut VisualTestContext) {
        for _ in 0..(seconds * 60.).round() as usize {
            cx.executor().advance_clock(STEP);
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
    }

    fn seen() -> Seen {
        Seen(std::rc::Rc::default())
    }

    #[test]
    fn a_wait_counts_in_full_and_a_pause_does_not() {
        let start = Instant::now();
        let mut clock = Clock { t: 0., last: Some(start), wait: 5. };
        assert_eq!(clock.tick(start + Duration::from_secs(5), false), LONGEST, "a step stays short");
        assert_eq!(clock.t, 5.);
        clock.wait = 0.;
        clock.tick(start + Duration::from_secs(60), false);
        assert!(clock.t < 5.2, "the window was away");
        clock.tick(start + Duration::from_secs(90), true);
        assert!(clock.t > 35., "a real time goes on");
    }

    #[test]
    fn less_motion_gives_one_picture() {
        let (seen, mut cx) = (seen(), TestAppContext::single());
        let cx = open::<Counts>(seen.clone(), &mut cx);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let count = seen.0.borrow().0;
        after(12., cx);
        assert_eq!(seen.0.borrow().0, count);
        assert!(seen.0.borrow().1.unwrap().still);
    }

    #[test]
    fn a_drawing_rests_when_the_mouse_leaves_the_window() {
        let (seen, mut cx) = (seen(), TestAppContext::single());
        let cx = open::<Counts>(seen.clone(), &mut cx);
        cx.simulate_mouse_move(gpui_kit::point(px(10.), px(10.)), None, gpui_kit::Modifiers::default());
        after(1., cx);
        assert!(seen.0.borrow().1.unwrap().hover);
        cx.simulate_event(MouseExitEvent {
            position: gpui_kit::point(px(-1.), px(10.)),
            pressed_button: None,
            modifiers: gpui_kit::Modifiers::default(),
        });
        after(0.1, cx);
        let count = seen.0.borrow().0;
        after(1., cx);
        assert!(!seen.0.borrow().1.unwrap().hover);
        assert_eq!(seen.0.borrow().0, count);
    }

    #[test]
    fn a_change_ends_at_once_in_a_window_that_the_user_left() {
        let now = |away| Now {
            t: 1.,
            dt: 0.016,
            still: away,
            away,
            dark: true,
            colors: Palette::dark(),
            edition: Edition::Release,
            mouse: None,
            hover: false,
        };
        let facts = |alone| MarkFacts { shape: Shape::SMALL, mood: Mood::Awake, alone, edition: None };
        let picture = |drawing: &mut MarkDrawing, alone, away| {
            let (width, height) = MarkDrawing::size(&facts(alone));
            let mut out = Bitmap::new(width, height);
            drawing.draw(&facts(alone), &now(away), &mut out);
            out
        };
        let ended = picture(&mut MarkDrawing::new(&facts(true)), true, true);
        let mut drawing = MarkDrawing::new(&facts(false));
        assert!(picture(&mut drawing, true, false) != ended, "in the window it takes some steps");
        let mut drawing = MarkDrawing::new(&facts(false));
        assert!(picture(&mut drawing, true, true) == ended);
    }

    #[test]
    fn the_time_to_undo_goes_on_without_motion() {
        let facts = DrainFacts { width: 40, seconds: 6., color: None };
        let mut cx = TestAppContext::single();
        let cx = open::<Drain>(facts, &mut cx);
        let lit = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                let mut out = Bitmap::new(40, 4);
                let now = Now {
                    t: 3.4,
                    dt: 0.,
                    still: true,
                    away: true,
                    dark: true,
                    colors: Design::global(cx).palette,
                    edition: Edition::Release,
                    mouse: None,
                    hover: false,
                };
                let next = Drain.draw(&facts, &now, &mut out);
                (out, next)
            })
        };
        let (_, next) = lit(cx);
        assert!(matches!(next, Next::After(wait) if wait < Duration::from_secs(1)), "{next:?}");
    }
}
