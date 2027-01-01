//! What each agent did, minute by minute: one lane for each agent, one bar for each minute of work, and the lines
//! between Claude and the agents that it started.

use super::{On, OnClick};
use crate::{
    Layout as _, Tokens as _, Type as _, motion,
    pixel::{Beat, BeatFacts, Dashes, Points, keep_spot, smooth, spot, spot_of},
    size,
};
use gpui_kit::{
    AnyElement, App, Bounds, ClickEvent, Div, FocusHandle, Hsla, MouseMoveEvent, Pixels, ScrollHandle, SharedString,
    Stateful, TestSupportExt as _, Window, accesskit::Role, base::ObservedElement, canvas, deferred, div, fill, point,
    prelude::*, px, relative, size as area,
};
use std::{ops::Range, rc::Rc};

/// The width of a minute, and of its bar.
const MINUTE: f32 = 6.;
const BAR: f32 = 4.;
const LANE: f32 = 26.;
/// The lanes that are drawn above and below the ones that the window shows.
const AROUND: f32 = 8.;
/// Between the bottom of a lane and its line.
const UNDER: f32 = 5.;
/// The names take a part of the page between these two widths.
const NAMES: (f32, f32, f32) = (150., 0.18, 220.);
const GAP: f32 = 16.;
/// The words over a bar are at its right when it has less room at its left.
const TIP: f32 = 330.;
/// How long the bars need to rise when the page opens.
const RISES: f32 = 0.5;
/// The mark of an hour, the line of a lane, and a task or a result on its way.
const HOUR: Dashes = Dashes { width: 1, height: 2, step: 6, down: true };
const FLOOR: Dashes = Dashes { width: 4, height: 1, step: 6, down: false };
const WAY: Dashes = Dashes { width: 2, height: 2, step: 4, down: true };

/// The kind of work of a minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScoreInk {
    Thinks,
    Reads,
    Searches,
    Changes,
    Runs,
    Fails,
}

impl ScoreInk {
    fn color(self, cx: &App) -> Hsla {
        let c = cx.colors();
        match self {
            Self::Thinks => c.text_faint,
            Self::Reads => c.text_soft,
            Self::Searches => c.hues.blue,
            Self::Changes => c.claude,
            Self::Runs => c.hues.violet,
            Self::Fails => c.removed,
        }
    }
}

/// A minute of work, by the minutes between it and now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoreBar {
    pub ago: u32,
    pub steps: u32,
    pub ink: ScoreInk,
}

impl ScoreBar {
    fn height(self) -> f32 {
        BAR + (self.steps.saturating_sub(1) * 2).min(12) as f32
    }
}

/// A task that Claude gives to the agent of a lane, or the result that comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScorePass {
    pub ago: u32,
    pub lane: usize,
    pub is_result: bool,
}

/// How far the bars of a page are on their way up, from 0 to 1. They rise when the page opens.
pub fn score_rise(window: &mut Window, cx: &mut App) -> f32 {
    if motion::is_still(cx) {
        return 1.;
    }
    let now = cx.background_executor().now();
    let since = *window.use_keyed_state("score-rise", cx, |_, _| now).read(cx);
    let part = now.duration_since(since).as_secs_f32() / RISES;
    if part < 1. {
        window.request_animation_frame();
    }
    smooth(0., 1., part)
}

/// The height of a bar at a part of the width of its lane. The last minutes come first.
fn risen(height: f32, rise: f32, place: f32) -> f32 {
    let part = (rise * 1.8 - (1. - place) * 0.8).clamp(0., 1.);
    (height * part / 2.).round() * 2.
}

/// The left of the bar of a minute.
fn bar_left(lane: Bounds<Pixels>, ago: u32) -> f32 {
    f32::from(lane.right()).round() - MINUTE - ago as f32 * MINUTE
}

/// The line of a lane, on a whole pixel.
fn base(lane: Bounds<Pixels>) -> f32 {
    f32::from(lane.bottom()).round() - UNDER
}

fn block(x: f32, y: f32, width: f32, height: f32, color: Hsla, window: &mut Window) {
    window.paint_quad(fill(Bounds::new(point(px(x), px(y)), area(px(width), px(height))), color));
}

/// The page takes the whole width.
pub fn score_page(
    id: &'static str,
    name: &'static str,
    focus: &FocusHandle,
    head: impl IntoElement,
    page: impl IntoElement,
) -> ObservedElement<Stateful<Div>> {
    div()
        .id(id)
        .test_support()
        .role(Role::Main)
        .aria_label(name)
        .track_focus(focus)
        .col()
        .size_full()
        .child(head)
        .child(page)
}

/// The names at the left, the time at the right.
fn columns(names: impl IntoElement, time: impl IntoElement) -> Div {
    let (least, part, most) = NAMES;
    let names = div().flex_none().w(relative(part)).min_w(px(least)).max_w(px(most)).child(names);
    div().flex().w_full().gap(px(GAP)).pl(px(20.)).pr(px(20.)).child(names).child(div().fill().child(time))
}

/// What the colors mean, and the hours: each one is some minutes before now.
pub fn score_hours(hours: Vec<(u32, SharedString)>, cx: &App) -> Div {
    let c = *cx.colors();
    let ink = |ink: ScoreInk, name: &'static str| {
        div().row().gap(px(5.)).child(div().size(px(6.)).flex_none().bg(ink.color(cx))).child(name)
    };
    let legend = div()
        .row()
        .gap(px(12.))
        .type_small()
        .text_color(c.text_soft)
        .whitespace_nowrap()
        .child(ink(ScoreInk::Reads, "Read"))
        .child(ink(ScoreInk::Searches, "Search"))
        .child(ink(ScoreInk::Changes, "Change"))
        .child(ink(ScoreInk::Runs, "Run"));
    let hour = |(ago, text): (u32, SharedString)| {
        let right = ago as f32 * MINUTE + MINUTE - BAR / 2. - 30.;
        div().absolute().right(px(right)).top_0().w(px(60.)).text_center().child(text)
    };
    let hours = div()
        .relative()
        .h(px(17.))
        .overflow_hidden()
        .type_small()
        .text_color(c.text_faint)
        .children(hours.into_iter().map(hour))
        .child(div().absolute().right_0().top_0().child("Now"));
    columns(legend, hours).flex_none().items_center().py(px(12.))
}

/// The lanes scroll under their hours.
pub fn score_lanes(id: &'static str, scroll: &ScrollHandle, hours: Div, parts: Vec<AnyElement>) -> Div {
    let lanes = div()
        .id(id)
        .test_support()
        .role(Role::List)
        .track_scroll(scroll)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .pb(px(40.))
        .children(parts.into_iter().map(|part| div().flex_none().child(part)));
    div().col().fill().min_h_0().child(hours).child(lanes)
}

/// A title over the lanes, at the place of their names.
pub fn score_title(title: impl IntoElement) -> Div {
    div().px(px(10.)).child(title)
}

/// A part of the page: the titles of a conversation, then its lanes. [`score_seen`] counts on the lanes being last.
pub fn score_part(split: Option<Div>, title: Div, lanes: impl IntoElement) -> AnyElement {
    div().children(split).child(title).child(lanes).into_any_element()
}

/// One agent: its name, what it does, and its bars.
pub struct ScoreLane {
    id: SharedString,
    name: SharedString,
    line: SharedString,
    bars: Rc<[ScoreBar]>,
    until: SharedString,
    works: bool,
    look: Option<(u32, SharedString)>,
    on_look: Option<On<Option<u32>>>,
    on_click: Option<OnClick>,
}

impl ScoreLane {
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, bars: Rc<[ScoreBar]>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            line: SharedString::default(),
            bars,
            until: SharedString::default(),
            works: false,
            look: None,
            on_look: None,
            on_click: None,
        }
    }

    pub fn line(mut self, line: impl Into<SharedString>) -> Self {
        self.line = line.into();
        self
    }

    /// The words at the start of the lane when its last minute is too old for the window.
    pub fn until(mut self, until: Option<impl Into<SharedString>>) -> Self {
        self.until = until.map(Into::into).unwrap_or_default();
        self
    }

    /// Its last minute is not over.
    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// The minute that the user looks at, and what the agent did in it.
    pub fn look(mut self, look: Option<(u32, impl Into<SharedString>)>) -> Self {
        self.look = look.map(|(ago, text)| (ago, text.into()));
        self
    }

    /// The pointer is over a minute, or it left the lane.
    pub fn on_look(mut self, action: impl Fn(Option<u32>, &mut Window, &mut App) + 'static) -> Self {
        self.on_look = Some(Rc::new(action));
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    fn name(&self, cx: &App) -> ObservedElement<Stateful<Div>> {
        let c = *cx.colors();
        let worked = match self.bars.len() {
            1 => "1 minute".to_string(),
            count => format!("{count} minutes"),
        };
        let parts = [&self.name, &self.line, &SharedString::from(worked)];
        let label = parts.into_iter().filter(|part| !part.is_empty()).map(|part| part.as_ref()).collect::<Vec<_>>();
        let action = self.on_click.clone();
        div()
            .id(SharedString::from(format!("lane-{}", self.id)))
            .test_support()
            .role(Role::ListItem)
            .aria_label(label.join(", "))
            .tab_index(0)
            .relative()
            .row()
            .h(px(LANE))
            .gap(px(8.))
            .rounded(px(size::RADIUS_SMALL))
            .cursor_pointer()
            .hover(move |s| s.text_color(c.text_strong))
            .focus_visible(move |s| s.text_color(c.link))
            .child(div().flex_none().max_w(relative(0.7)).truncate().child(self.name.clone()))
            .child(div().fill().truncate().type_small().text_color(c.text_faint).child(self.line.clone()))
            .when_some(action, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }

    fn bars(self, rise: f32, window: &Window, cx: &App) -> AnyElement {
        let place = SharedString::from(format!("bars-{}", self.id));
        let looked = self.look.as_ref().map(|(ago, _)| *ago);
        let lane = spot_of(place.clone(), window, cx);
        let tip = self.look.clone().map(|(ago, text)| {
            let left = lane.map(|lane| bar_left(lane, ago) - f32::from(lane.left()));
            words(ago, left, text, cx)
        });
        let live = self.bars.iter().find(|bar| bar.ago == 0 && self.works && looked != Some(0)).map(|bar| {
            let facts = BeatFacts { color: bar.ink.color(cx) };
            let beat = Points::<Beat>::new("beat", facts);
            div().absolute().right(px(MINUTE - BAR)).bottom(px(UNDER + 1.)).child(beat)
        });
        let hides_last = live.is_some();
        if lane.is_none() {
            window.request_animation_frame();
        }
        let is_seen = |lane| self.bars.iter().any(|bar| bar_left(lane, bar.ago) >= f32::from(lane.left()));
        let until = lane.filter(|lane| !self.bars.is_empty() && !is_seen(*lane)).map(|_| {
            let words = div().absolute().left_0().bottom(px(UNDER + 1.)).type_small();
            words.text_color(cx.colors().text_faint).child(self.until.clone())
        });
        let strong = cx.colors().text_strong;
        let colors: Vec<Hsla> =
            self.bars.iter().map(|bar| if looked == Some(bar.ago) { strong } else { bar.ink.color(cx) }).collect();
        let bars = self.bars.clone();
        let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if !window.content_mask().bounds.intersects(&bounds) {
                return;
            }
            let (left, bottom) = (f32::from(bounds.left()), base(bounds) - 1.);
            let wide = f32::from(bounds.size.width).max(1.);
            for (bar, color) in bars.iter().zip(&colors) {
                let x = bar_left(bounds, bar.ago);
                let height = risen(bar.height(), rise, (x - left) / wide);
                if x >= left && height > 0. && !(hides_last && bar.ago == 0) {
                    block(x, bottom - height, BAR, height, *color, window);
                }
            }
        };
        let (look, leave, act) = (self.on_look.clone(), self.on_look, self.on_click.filter(|_| looked.is_some()));
        div()
            .id(place.clone())
            .test_support()
            .relative()
            .h(px(LANE))
            .w_full()
            .when(looked.is_some(), |el| el.cursor_pointer())
            .child(canvas(|_, _, _| (), paint).absolute().size_full())
            .child(spot(place.clone()))
            .children(until)
            .children(live)
            .children(tip)
            .when_some(look, |el, look| {
                el.on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                    let Some(lane) = spot_of(place.clone(), window, cx) else { return };
                    let ago = (f32::from(lane.right() - event.position.x) / MINUTE).max(0.) as u32;
                    look(Some(ago), window, cx);
                })
            })
            .when_some(leave, |el, leave| {
                el.on_hover(move |over, window, cx| {
                    if !over {
                        leave(None, window, cx);
                    }
                })
            })
            .when_some(act, |el, act| el.on_click(move |event, window, cx| act(event, window, cx)))
            .into_any_element()
    }
}

/// The name of the place where the letters of an agent leave and land.
pub fn face_of(id: &str) -> SharedString {
    format!("face-{id}").into()
}

/// What an agent did at a minute, over its bar.
fn words(ago: u32, left: Option<f32>, text: SharedString, cx: &App) -> impl IntoElement {
    let words = div()
        .px(px(8.))
        .py(px(4.))
        .max_w(px(TIP))
        .rounded(px(size::RADIUS))
        .bg(cx.colors().inverse)
        .text_color(cx.colors().on_inverse)
        .type_small()
        .truncate()
        .child(text);
    let at = div().absolute().bottom(px(LANE - 2.));
    let at = match left {
        Some(left) if left < TIP => at.left(px(left.max(0.))),
        _ => at.right(px(ago as f32 * MINUTE)),
    };
    deferred(at.child(words)).with_priority(1)
}

/// The top of the lanes of a part of the page. They end the part, under its title.
fn lanes_top(scroll: &ScrollHandle, part: usize, count: usize) -> Option<f32> {
    let part = scroll.bounds_for_item(part)?;
    Some(f32::from(part.bottom() + scroll.offset().y) - LANE * count as f32)
}

/// The lanes of a part of the page that the window shows, with some around them. The page builds no other lane.
pub fn score_seen(scroll: &ScrollHandle, part: usize, count: usize, window: &Window) -> Range<usize> {
    let view = scroll.bounds();
    let (top, from, to) = match lanes_top(scroll, part, count) {
        Some(top) => (top, view.top().into(), view.bottom().into()),
        None => (0., 0., f32::from(window.viewport_size().height)),
    };
    seen(top, from, to, count)
}

fn seen(top: f32, from: f32, to: f32, count: usize) -> Range<usize> {
    let last = (((to - top) / LANE).ceil() + AROUND).max(0.) as usize;
    let first = (((from - top) / LANE).floor() - AROUND).max(0.) as usize;
    let last = last.min(count);
    first.min(last)..last
}

/// Scrolls until a lane shows, with the words over it.
pub fn score_reveal(scroll: &ScrollHandle, part: usize, count: usize, lane: usize) {
    let Some(top) = lanes_top(scroll, part, count) else { return };
    let (view, offset, top) = (scroll.bounds(), scroll.offset(), px(top + LANE * lane as f32));
    let above = (view.top() + px(LANE * 2.) - top).max(px(0.));
    let under = (view.bottom() - px(LANE) - top).min(px(0.));
    let by = if above > px(0.) { above } else { under };
    scroll.set_offset(point(offset.x, (offset.y + by).min(px(0.))));
}

/// The lanes of one conversation. Claude has the first one.
pub struct ScoreGroup {
    /// The lanes of [`score_seen`]. The other ones take their place and nothing more.
    pub lanes: Vec<ScoreLane>,
    /// The number of the first of these lanes.
    pub first: usize,
    /// The face of each agent of the conversation. A letter also goes to one that the window does not show.
    pub faces: Rc<[SharedString]>,
    pub passes: Rc<[ScorePass]>,
    /// The minutes before now of each mark.
    pub hours: Rc<[u32]>,
    /// From [`score_rise`].
    pub rise: f32,
}

pub fn score_group(group: ScoreGroup, window: &Window, cx: &App) -> impl IntoElement {
    let ScoreGroup { lanes, first: start, faces, passes, hours, rise } = group;
    let c = *cx.colors();
    let (count, end) = (faces.len(), start + lanes.len());
    let names: Vec<_> = lanes.iter().map(|lane| lane.name(cx)).collect();
    let bars: Vec<_> = lanes.into_iter().map(|lane| lane.bars(rise, window, cx)).collect();
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, cx: &mut App| {
        // A letter leaves from the last minute.
        let side = px(LANE - 2. * UNDER);
        for (lane, face) in faces.iter().enumerate() {
            let corner = point(bounds.right() - side, bounds.top() + px(LANE * (lane + 1) as f32) - side);
            keep_spot(face.clone(), Bounds::new(corner, area(side, side)), window, cx);
        }
        let seen = window.content_mask().bounds.intersect(&bounds);
        if seen.size.height <= px(0.) {
            return;
        }
        let is_drawn = |y: Pixels| (start..end).contains(&((f32::from(y - bounds.top()) / LANE) as usize));
        if !is_drawn(seen.top()) || !is_drawn(seen.bottom() - px(1.)) {
            window.request_animation_frame();
        }
        let left = f32::from(bounds.left()).round();
        let (top, bottom) = (f32::from(bounds.top()).round(), f32::from(bounds.bottom()).round());
        let (first, last) = (f32::from(seen.top()), f32::from(seen.bottom()));
        let is_seen = |y: f32| y >= first - LANE && y <= last;
        let line = |lane: usize| top + LANE * (lane + 1) as f32 - UNDER;
        let middle = |ago: u32| bar_left(bounds, ago) + 1.;
        for x in hours.iter().map(|ago| middle(*ago)).filter(|x| *x > left) {
            HOUR.paint((x, top), bottom - top, c.line_strong, window, cx);
        }
        let wide = f32::from(bounds.right()).round() - left;
        for y in (0..count).map(line).filter(|y| is_seen(*y)) {
            FLOOR.paint((left, y), wide, c.line_strong, window, cx);
        }
        for pass in passes.iter().filter(|_| rise >= 1.) {
            let (x, from, to) = (middle(pass.ago), line(0), line(pass.lane));
            if x < left {
                continue;
            }
            let color = if pass.is_result { c.claude } else { c.text_soft };
            WAY.paint((x, from + 2.), to - from - 2., color, window, cx);
            let (end, start) = if pass.is_result { (from, to) } else { (to, from) };
            block(x - 2., end - 2., 6., 6., color, window);
            block(x - 1., start - 1., 4., 4., color, window);
        }
    };
    let lines = canvas(|_, _, _| (), paint).absolute().top_0().left_0().size_full();
    let lanes = || div().col().h(px(LANE * count as f32)).pt(px(LANE * start as f32));
    columns(lanes().children(names), lanes().relative().child(lines).children(bars))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_is_on_a_whole_pixel_and_the_last_minute_is_at_the_right() {
        let lane = Bounds::new(point(px(100.4), px(10.3)), area(px(600.), px(LANE)));
        assert_eq!(bar_left(lane, 0), 694.);
        assert_eq!(bar_left(lane, 10), 634.);
        assert_eq!(base(lane).fract(), 0.);
    }

    #[test]
    fn the_bars_rise_from_the_last_minute_to_the_first() {
        let bars = |rise| [0., 0.5, 1.].map(|place| risen(12., rise, place));
        assert_eq!([bars(0.), bars(1.)], [[0.; 3], [12.; 3]]);
        let [first, middle, last] = bars(0.5);
        assert!(first < middle && middle < last, "{first}, {middle}, {last}");
    }

    #[test]
    fn only_the_lanes_of_the_window_and_some_around_them_are_drawn() {
        let around = AROUND as usize;
        assert_eq!(seen(0., 0., LANE * 10., 200), 0..10 + around);
        assert_eq!(seen(-LANE * 50., 0., LANE * 10., 200), 50 - around..60 + around);
        assert_eq!(seen(0., 0., LANE * 10., 3), 0..3, "a short conversation has all its lanes");
        assert!(seen(LANE * 100., 0., LANE * 10., 200).is_empty(), "below the window");
        assert!(seen(-LANE * 300., 0., LANE * 10., 200).is_empty(), "above the window");
    }

    #[test]
    fn a_minute_with_many_steps_stays_in_its_lane() {
        let bar = |steps| ScoreBar { ago: 0, steps, ink: ScoreInk::Reads }.height();
        assert_eq!([bar(0), bar(1), bar(3), bar(500)], [4., 4., 8., 16.]);
    }
}
