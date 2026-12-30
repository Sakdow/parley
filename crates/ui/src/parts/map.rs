//! The map of a change: the surface that the user moves, its parts, and the lines between them.

use super::{Field, MapCamera, On, OnClick};
use crate::{Layout as _, Tokens as _, Type as _, motion, size, style};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Background, Bounds, ClickEvent, Div, ElementId, Entity,
    Focusable as _, Hsla, MouseButton, PathBuilder, Pixels, Point, SharedString, Stateful, TestSupportExt as _, Window,
    accesskit::Role, base::ObservedElement, canvas, component::input::InputState, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, size as area,
};
use std::{rc::Rc, sync::Arc, time::Duration};

/// The width and the height of a part at the scale 1.
pub const MAP_PART: (f32, f32) = (200., 52.);
/// The bar of the review covers this height at the bottom of the map.
pub const MAP_LOW: f32 = 66.;
const DOTS: f32 = 22.;
/// Between the end of a line and its part.
const BEFORE_PART: f32 = 4.;
/// A curve leaves a part flat on this length at least.
const FLAT: f32 = 34.;
/// A line that goes around the parts of its column.
const AROUND: f32 = 46.;
const WALK: Duration = Duration::from_millis(1800);
/// The part of a line that the walk lights.
const WALKER: f32 = 0.07;
/// Words on more lines than this say nothing. The legend has the meaning of the colors.
const MOST_WORDS: usize = 4;
/// The straight pieces that stand for a curve.
const PIECES: usize = 24;

/// What a line says of its link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MapInk {
    /// Nothing changes.
    Plain,
    Changed,
    New,
    Removed,
    /// The way that the user follows.
    Walk,
}

impl MapInk {
    fn color(self, cx: &App) -> Hsla {
        let c = cx.colors();
        match self {
            Self::Plain => c.line_strong,
            Self::Changed => c.text_soft,
            Self::New => c.hues.blue,
            Self::Removed => c.removed,
            Self::Walk => c.text_strong,
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Plain => 1.3,
            Self::Walk => 2.,
            Self::Changed | Self::New | Self::Removed => 1.7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapShape {
    /// From a side of a part to the side of another one.
    Across,
    /// From a part to the one above it or below it.
    Down,
    /// Between two parts of a column that do not touch.
    Around,
}

/// A line between two parts. The arrow is at the last point.
#[derive(Debug, Clone)]
pub struct MapLine {
    pub points: Arc<[(f32, f32)]>,
    pub shape: MapShape,
    pub ink: MapInk,
    pub is_lit: bool,
    /// A word on the middle of the line.
    pub word: Option<SharedString>,
}

/// A piece of a line, from a point to another one with the two points that bend it.
#[derive(Debug, Clone, Copy)]
struct Bend {
    from: (f32, f32),
    first: (f32, f32),
    second: (f32, f32),
    to: (f32, f32),
}

impl Bend {
    fn is_flat(&self) -> bool {
        self.first == self.from
    }

    fn at(&self, t: f32) -> (f32, f32) {
        let u = 1. - t;
        let mix =
            |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d;
        (
            mix(self.from.0, self.first.0, self.second.0, self.to.0),
            mix(self.from.1, self.first.1, self.second.1, self.to.1),
        )
    }
}

impl MapLine {
    /// The pieces of the line, and the way that the arrow looks.
    fn bends(&self) -> (Vec<Bend>, (f32, f32)) {
        let ([.., before, last], count) = (&*self.points, self.points.len()) else { return Default::default() };
        let sign = |from: f32, to: f32| if to < from { -1. } else { 1. };
        let way = match self.shape {
            MapShape::Across => (sign(before.0, last.0), 0.),
            MapShape::Down => (0., sign(before.1, last.1)),
            MapShape::Around => (-1., 0.),
        };
        let end = (last.0 - way.0 * BEFORE_PART, last.1 - way.1 * BEFORE_PART);
        let bend = |(at, pair): (usize, &[(f32, f32)])| {
            let (from, to) = (pair[0], if at + 2 == count { end } else { pair[1] });
            let straight = Bend { from, first: from, second: to, to };
            match self.shape {
                MapShape::Down => straight,
                MapShape::Across if (from.1 - to.1).abs() < 0.5 => straight,
                MapShape::Across => {
                    let side = sign(from.0, to.0) * ((to.0 - from.0).abs() / 2.).max(FLAT);
                    Bend { first: (from.0 + side, from.1), second: (to.0 - side, to.1), ..straight }
                }
                MapShape::Around => {
                    let out = from.0.max(to.0) + AROUND;
                    Bend { first: (out, from.1), second: (out, to.1), ..straight }
                }
            }
        };
        (self.points.windows(2).enumerate().map(bend).collect(), way)
    }

    fn middle(&self) -> Option<(f32, f32)> {
        let (bends, _) = self.bends();
        bends.get(bends.len() / 2).map(|bend| bend.at(0.5))
    }
}

/// The surface of the map. The caller adds what moves it.
pub fn map_surface(name: impl Into<SharedString>, held: bool, cx: &App) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    let dots = canvas(|_, _, _| (), move |bounds, (), window, _| paint_dots(bounds, c.line, window));
    div()
        .id("map-board")
        .test_support()
        .role(Role::Group)
        .aria_label(name.into())
        .relative()
        .size_full()
        .overflow_hidden()
        .bg(c.window)
        .type_body()
        .when_else(held, |el| el.cursor_grabbing(), |el| el.cursor_grab())
        .child(dots.absolute().size_full())
}

fn paint_dots(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let count = |length: Pixels| (f32::from(length) / DOTS).ceil() as usize;
    for row in 0..count(bounds.size.height) {
        for column in 0..count(bounds.size.width) {
            let at = bounds.origin + point(px(column as f32 * DOTS + 10.), px(row as f32 * DOTS + 10.));
            window.paint_quad(fill(Bounds::new(at, area(px(1.), px(1.))), color));
        }
    }
}

/// Tells the size of the surface each time that it changes.
pub fn map_size(on_size: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> impl IntoElement {
    canvas(move |bounds, window, cx| on_size(bounds, window, cx), |_, (), _, _| {}).absolute().size_full()
}

/// The lines, under the parts. Those that are lit come over the others.
pub fn map_lines(camera: MapCamera, mut lines: Vec<MapLine>, cx: &App) -> Div {
    let c = *cx.colors();
    let zoom = camera.zoom;
    lines.sort_by_key(|line| (line.is_lit, line.ink));
    let word = |line: &MapLine| {
        let (x, y) = line.middle().map(|(x, y)| camera.on_page(x, y))?;
        let word = line.word.clone().filter(|_| line.is_lit)?;
        let chip = div()
            .px(px(7. * zoom))
            .rounded(px(size::RADIUS_SMALL * zoom))
            .bg(c.window)
            .text_size(scaled(12., zoom))
            .line_height(px(18. * zoom))
            .font_family(style::mono())
            .text_color(line.ink.color(cx))
            .child(word);
        // The box has a known width, so the word is on the middle of the line.
        let place = div().absolute().left(px(x - 60. * zoom)).top(px(y - 9. * zoom)).w(px(120. * zoom));
        Some(place.flex().justify_center().child(chip))
    };
    let mut words: Vec<_> = lines.iter().filter_map(word).collect();
    if words.len() > MOST_WORDS {
        words.clear();
    }
    let walks: Vec<_> = lines.iter().filter(|line| line.ink == MapInk::Walk).map(flat).collect();
    let colors: Vec<Hsla> =
        lines.iter().map(|line| line.ink.color(cx).opacity(if line.is_lit { 1. } else { 0.22 })).collect();
    let paint = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            for (line, color) in lines.iter().zip(&colors) {
                paint_line(line, *color, camera, bounds.origin, window);
            }
        },
    );
    let walker = (!walks.is_empty() && !motion::is_still(cx)).then(|| {
        let walks: Rc<[Vec<(f32, f32)>]> = walks.into();
        let color = c.text_strong;
        div().absolute().size_full().with_animation(
            "map-walk",
            Animation::new(WALK).repeat().with_max_fps(30.),
            move |el, t| {
                let walks = walks.clone();
                let paint = canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        for walk in walks.iter() {
                            paint_walker(walk, t, color, camera, bounds.origin, window);
                        }
                    },
                );
                el.child(paint.size_full())
            },
        )
    });
    div().absolute().size_full().child(paint.absolute().size_full()).children(walker).children(words)
}

fn paint_line(line: &MapLine, color: Hsla, camera: MapCamera, origin: Point<Pixels>, window: &mut Window) {
    const HEAD: (f32, f32) = (5., 4.5);
    let (bends, way) = line.bends();
    let (Some(first), Some(last)) = (bends.first(), bends.last()) else { return };
    let at = |(x, y): (f32, f32)| {
        let (x, y) = camera.on_page(x, y);
        origin + point(px(x), px(y))
    };
    let width = px(line.ink.width() * camera.zoom.clamp(0.7, 1.3));
    let mut path = PathBuilder::stroke(width);
    if line.ink == MapInk::Removed {
        path = path.dash_array(&[px(5.), px(5.)]);
    }
    path.move_to(at(first.from));
    for bend in &bends {
        match bend.is_flat() {
            true => path.line_to(at(bend.to)),
            false => path.cubic_bezier_to(at(bend.to), at(bend.first), at(bend.second)),
        }
    }
    let (x, y) = last.to;
    let wing = |side: f32| (x - way.0 * HEAD.0 + way.1 * side, y - way.1 * HEAD.0 + way.0 * side);
    let mut head = PathBuilder::stroke(width);
    head.move_to(at(wing(-HEAD.1)));
    head.line_to(at((x, y)));
    head.line_to(at(wing(HEAD.1)));
    for path in [path.build(), head.build()].into_iter().flatten() {
        window.paint_path(path, Background::from(color));
    }
}

/// The line as straight pieces.
fn flat(line: &MapLine) -> Vec<(f32, f32)> {
    let (bends, _) = line.bends();
    let start = bends.first().map(|bend| bend.from);
    let steps = bends.iter().flat_map(|bend| {
        let count = if bend.is_flat() { 1 } else { PIECES };
        (1..=count).map(move |step| bend.at(step as f32 / count as f32))
    });
    start.into_iter().chain(steps).collect()
}

/// The points of a line between two parts of its length.
fn piece(points: &[(f32, f32)], from: f32, to: f32) -> Vec<(f32, f32)> {
    let length = |pair: &[(f32, f32)]| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
    let total: f32 = points.windows(2).map(length).sum();
    let (from, to) = (from.max(0.) * total, to.min(1.) * total);
    let mut done = 0.;
    let mut found = Vec::new();
    for pair in points.windows(2) {
        let long = length(pair);
        let (start, end) = ((from - done).max(0.), (to - done).min(long));
        if long > 0. && start < end {
            let at = |part: f32| {
                (pair[0].0 + (pair[1].0 - pair[0].0) * part / long, pair[0].1 + (pair[1].1 - pair[0].1) * part / long)
            };
            if found.is_empty() {
                found.push(at(start));
            }
            found.push(at(end));
        }
        done += long;
    }
    found
}

fn paint_walker(
    walk: &[(f32, f32)],
    t: f32,
    color: Hsla,
    camera: MapCamera,
    origin: Point<Pixels>,
    window: &mut Window,
) {
    let end = t * (1. + WALKER);
    let points = piece(walk, end - WALKER, end);
    let Some((first, others)) = points.split_first() else { return };
    let at = |(x, y): (f32, f32)| {
        let (x, y) = camera.on_page(x, y);
        origin + point(px(x), px(y))
    };
    let mut path = PathBuilder::stroke(px(4. * camera.zoom.clamp(0.7, 1.3)));
    path.move_to(at(*first));
    others.iter().for_each(|to| path.line_to(at(*to)));
    if let Ok(path) = path.build() {
        window.paint_path(path, Background::from(color));
    }
}

/// A size of text that follows the scale. The steps are of half a pixel, so a zoom makes few new letters.
fn scaled(size: f32, zoom: f32) -> Pixels {
    style::text((size * zoom * 2.).round() / 2.)
}

/// A part of the map: a module, a file or a function.
#[derive(IntoElement)]
pub struct MapNode {
    id: ElementId,
    name: SharedString,
    under: SharedString,
    line: Option<SharedString>,
    at: (f32, f32),
    camera: MapCamera,
    added: u32,
    removed: u32,
    is_new: bool,
    is_same: bool,
    is_outside: bool,
    is_picked: bool,
    is_muted: bool,
    on_click: Option<OnClick>,
    on_hover: Option<On<bool>>,
}

impl MapNode {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, at: (f32, f32), camera: MapCamera) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            under: SharedString::default(),
            line: None,
            at,
            camera,
            added: 0,
            removed: 0,
            is_new: false,
            is_same: false,
            is_outside: false,
            is_picked: false,
            is_muted: false,
            on_click: None,
            on_hover: None,
        }
    }

    pub fn under(mut self, under: impl Into<SharedString>) -> Self {
        self.under = under.into();
        self
    }

    /// The number of its line. A long name of file never hides it.
    pub fn line(mut self, line: u32) -> Self {
        self.line = Some(format!(":{line}").into());
        self
    }

    pub fn counts(mut self, added: u32, removed: u32) -> Self {
        (self.added, self.removed) = (added, removed);
        self
    }

    pub fn fresh(mut self, is_new: bool) -> Self {
        self.is_new = is_new;
        self
    }

    /// The change does not touch it.
    pub fn same(mut self, is_same: bool) -> Self {
        self.is_same = is_same;
        self
    }

    /// It is in another repository.
    pub fn outside(mut self, is_outside: bool) -> Self {
        self.is_outside = is_outside;
        self
    }

    pub fn picked(mut self, is_picked: bool) -> Self {
        self.is_picked = is_picked;
        self
    }

    pub fn muted(mut self, is_muted: bool) -> Self {
        self.is_muted = is_muted;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    pub fn on_hover(mut self, action: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_hover = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for MapNode {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let zoom = self.camera.zoom;
        let k = |length: f32| px(length * zoom);
        let (x, y) = self.camera.on_page(self.at.0, self.at.1);
        let edge = if self.is_picked { 2. } else { 1. };
        let faint = c.text_faint.opacity(0.55);
        let ink = |color: Hsla| if self.is_muted { faint } else { color };
        let count = |count: u32, sign: char, color: Hsla| {
            (count > 0).then(|| div().flex_none().ml(k(6.)).text_color(ink(color)).child(format!("{sign}{count}")))
        };
        let dot = self.is_new.then(|| div().flex_none().size(k(7.)).ml(k(6.)).rounded_full().bg(c.hues.blue));
        let radius = if self.is_outside { MAP_PART.1 / 2. } else { size::RADIUS_CARD };
        let side = if self.is_outside { 20. } else { 12. };
        let name = div()
            .row()
            .h(k(19.))
            .line_height(k(19.))
            .text_size(scaled(13., zoom))
            .strong()
            .text_color(ink(c.text_strong))
            .child(div().fill().truncate().child(self.name.clone()))
            .children(dot);
        let under = div()
            .row()
            .h(k(18.))
            .line_height(k(18.))
            .text_size(scaled(12., zoom))
            .text_color(ink(c.text_faint))
            .child(div().flex_initial().min_w_0().truncate().child(self.under.clone()))
            .children(self.line.map(|line| div().flex_none().child(line)))
            .child(div().flex_1())
            .children(count(self.added, '+', c.added))
            .children(count(self.removed, '−', c.removed));
        // The user moves the surface, so a part can go over its edge. It is an item of the drawing, not a button.
        div()
            .id(self.id)
            .test_support()
            .role(Role::ListItem)
            .aria_label(self.name)
            .aria_selected(self.is_picked)
            .tab_index(0)
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(k(MAP_PART.0))
            .h(k(MAP_PART.1))
            .px(px(side * zoom - edge))
            .pt(px(7. * zoom - edge))
            .rounded(k(radius))
            .bg(if self.is_same { c.window } else { c.raised })
            .border(px(edge))
            .border_color(if self.is_picked { c.text_strong } else { c.line_strong })
            .when(self.is_same && !self.is_picked, |el| el.border_dashed())
            .when(!self.is_picked, |el| el.hover(move |s| s.border_color(c.text_soft)))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(name)
            .child(under)
            .when_some(self.on_hover, |el, action| el.on_hover(move |over, window, cx| action(*over, window, cx)))
            .when_some(self.on_click, |el, action| {
                el.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx);
                })
            })
    }
}

/// A mark on a corner of a part: its comments, or its steps on the way that the user follows.
#[derive(IntoElement)]
pub struct MapBadge {
    text: SharedString,
    at: (f32, f32),
    camera: MapCamera,
    look: BadgeLook,
    is_muted: bool,
    action: Option<(ElementId, SharedString, OnClick)>,
}

#[derive(Clone, Copy, PartialEq)]
enum BadgeLook {
    Waits,
    Read,
    Step,
}

impl MapBadge {
    /// The number of the comments of the part at `at`. `waits` is for those that the user did not read.
    pub fn comments(count: usize, waits: bool, at: (f32, f32), camera: MapCamera) -> Self {
        let look = if waits { BadgeLook::Waits } else { BadgeLook::Read };
        let at = (at.0 + MAP_PART.0 - 13., at.1 - 11.);
        Self { text: count.to_string().into(), at, camera, look, is_muted: false, action: None }
    }

    pub fn steps(steps: impl Into<SharedString>, at: (f32, f32), camera: MapCamera) -> Self {
        let at = (at.0 - 11., at.1 - 11.);
        Self { text: steps.into(), at, camera, look: BadgeLook::Step, is_muted: false, action: None }
    }

    /// Its part has nothing to do with the one under the pointer.
    pub fn muted(mut self, is_muted: bool) -> Self {
        self.is_muted = is_muted;
        self
    }

    pub fn on_click(
        mut self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((id.into(), name.into(), Rc::new(action)));
        self
    }
}

impl RenderOnce for MapBadge {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        const RING: f32 = 3.;
        let c = *cx.colors();
        let zoom = self.camera.zoom;
        let k = |length: f32| px(length * zoom);
        let (x, y) = self.camera.on_page(self.at.0 - RING, self.at.1 - RING);
        let (back, ink) = match self.look {
            BadgeLook::Waits => (c.signal, c.on_signal()),
            BadgeLook::Read => (c.line_strong, c.text_strong),
            BadgeLook::Step => (c.inverse, c.on_inverse),
        };
        let mark = div()
            .row()
            .justify_center()
            .min_w(k(24.))
            .h(k(22.))
            .px(k(7.))
            .rounded(k(11.))
            .bg(back)
            .whitespace_nowrap()
            .text_size(scaled(12., zoom))
            .line_height(k(22.))
            .strong()
            .text_color(ink)
            .when(self.is_muted, |el| el.opacity(0.35))
            .child(self.text);
        let ring = div().absolute().left(px(x)).top(px(y)).p(k(RING)).rounded(k(11. + RING)).bg(c.window).child(mark);
        match self.action {
            None => ring.into_any_element(),
            Some((id, name, action)) => ring
                .id(id)
                .test_support()
                .role(Role::Link)
                .aria_label(name)
                .tab_index(0)
                .cursor_pointer()
                .hover(|s| s.opacity(0.88))
                .focus_visible(move |s| s.bg(c.link))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx);
                })
                .into_any_element(),
        }
    }
}

/// The controls at the top of the map. A click in them does not move it.
pub fn map_tools(tools: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
    let tools = div().row().h_full().px(px(16.)).gap(px(8.)).children(tools);
    div().absolute().left_0().right_0().top_0().child(ground(180., px(58.), cx).child(tools))
}

/// The drawing fades under the controls at an edge of the map, so no text is over another one.
fn ground(angle: f32, height: Pixels, cx: &App) -> Div {
    let color = cx.colors().window;
    let fade = linear_gradient(angle, linear_color_stop(color, 0.75), linear_color_stop(color.opacity(0.), 1.));
    div().w_full().h(height).occlude().bg(fade)
}

pub fn map_find(state: &Entity<InputState>, window: &Window, cx: &App) -> impl IntoElement {
    let c = cx.colors();
    let focused = state.focus_handle(cx).is_focused(window);
    div()
        .id("map-find")
        .test_support()
        .row()
        .flex_none()
        .w(px(150.))
        .h(px(size::BUTTON_TEXT))
        .px(px(9.))
        .rounded(px(size::RADIUS_FIELD))
        .bg(c.field())
        .border_1()
        .border_color(if focused { c.text_faint } else { c.line_strong })
        .child(Field::new(state, "Find on the map").icon(crate::Icon::Search).bare())
}

/// The scale, what the lines mean, and what has no place, over the height `low`. It has one line: the notes are cut
/// before the parts.
pub fn map_foot(
    low: f32,
    parts: impl IntoIterator<Item = AnyElement>,
    notes: impl IntoIterator<Item = SharedString>,
    cx: &App,
) -> Div {
    let part = |part: AnyElement| div().flex_none().child(part);
    let note = |note: SharedString| div().min_w_0().truncate().child(note);
    let parts = div()
        .absolute()
        .left(px(14.))
        .right(px(14.))
        .bottom(px(low))
        .row()
        .gap(px(16.))
        .type_small()
        .text_color(cx.colors().text_faint)
        .children(parts.into_iter().map(part))
        .children(notes.into_iter().map(note));
    div().absolute().left_0().right_0().bottom_0().child(ground(0., px(low + 46.), cx).child(parts))
}

/// Buttons that touch each other.
pub fn map_zoom(buttons: impl IntoIterator<Item = AnyElement>) -> Div {
    div().row().gap(px(2.)).children(buttons)
}

/// What each line means.
pub fn map_legend(inks: impl IntoIterator<Item = (MapInk, &'static str)>, cx: &App) -> Div {
    let item =
        |(ink, name): (MapInk, &'static str)| div().row().gap(px(7.)).child(map_sample(ink, 16., cx)).child(name);
    div().row().gap(px(16.)).children(inks.into_iter().map(item))
}

/// A short line, as on the map.
pub(super) fn map_sample(ink: MapInk, width: f32, cx: &App) -> Div {
    const DASH: f32 = 4.;
    let color = ink.color(cx);
    let line = |width: f32| div().h(px(2.)).w(px(width)).bg(color);
    let row = div().row().flex_none().w(px(width)).justify_between();
    match ink {
        MapInk::Removed => row.children((0..3).map(|_| line(DASH))),
        _ => row.child(line(width)),
    }
}

/// The page of a change without a map.
pub fn map_off(text: impl Into<SharedString>, action: Option<AnyElement>, cx: &App) -> Div {
    div().relative().size_full().bg(cx.colors().pane).child(map_says(text, action, cx))
}

/// Why the map has nothing to draw, in its middle.
pub fn map_says(text: impl Into<SharedString>, action: Option<AnyElement>, cx: &App) -> Div {
    let text = div().type_row().text_color(cx.colors().text_faint).child(text.into());
    div()
        .absolute()
        .size_full()
        .col()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .px(px(24.))
        .text_center()
        .child(text)
        .children(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(points: &[(f32, f32)], shape: MapShape) -> MapLine {
        MapLine { points: points.into(), shape, ink: MapInk::New, is_lit: true, word: None }
    }

    #[test]
    fn a_line_stops_before_its_part_and_its_arrow_looks_at_it() {
        let ends = |points: &[(f32, f32)], shape| {
            let (bends, way) = line(points, shape).bends();
            (bends.last().map(|bend| bend.to), way)
        };
        assert_eq!(ends(&[(0., 0.), (90., 40.)], MapShape::Across), (Some((86., 40.)), (1., 0.)));
        assert_eq!(ends(&[(90., 0.), (0., 40.)], MapShape::Across), (Some((4., 40.)), (-1., 0.)));
        assert_eq!(ends(&[(10., 80.), (10., 0.)], MapShape::Down), (Some((10., 4.)), (0., -1.)));
        assert_eq!(ends(&[(10., 0.), (10., 90.)], MapShape::Around), (Some((14., 90.)), (-1., 0.)));
        assert_eq!(ends(&[(0., 0.)], MapShape::Across), (None, (0., 0.)));
    }

    #[test]
    fn the_word_is_on_the_middle_of_the_line() {
        let (x, y) = line(&[(0., 0.), (104., 40.)], MapShape::Across).middle().expect("a line");
        assert!((x - 50.).abs() < 0.01 && (y - 20.).abs() < 0.01, "{x} {y}");
    }

    #[test]
    fn a_piece_of_a_line_has_its_length() {
        let points = [(0., 0.), (10., 0.), (10., 10.)];
        assert_eq!(piece(&points, 0.25, 0.75), [(5., 0.), (10., 0.), (10., 5.)]);
        assert_eq!(piece(&points, -0.5, 0.25), [(0., 0.), (5., 0.)]);
        assert!(piece(&points, 1.1, 1.2).is_empty());
    }
}
