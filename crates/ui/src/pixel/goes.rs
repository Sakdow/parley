//! What goes from the message box to the conversation, or from the conversation to its summary.

use super::{Painter, TextLine, fine, hash, mix, smooth, toss};
use gpui_kit::{App, Bounds, Pixels, SharedString, Window};

/// The dot of a question, and the points that make it.
const DOT: f32 = 8.;
const CELL: f32 = 2.;
/// The seconds until the dot is in the conversation. It rests there a moment.
const FLIES: f32 = 0.62;
const ARRIVES: f32 = 0.7;
/// The icon of the line, from the corner of the line.
const ICON: (f32, f32) = (4., 11.);
/// The points of the messages that go into the summary, at most.
const POINTS: usize = 1_600;
const POINT: f32 = 3.;
const TEXT_LINE: f32 = 20.;
/// How long the messages take to make their summary, and when the points give their place to its words.
pub const PACKS: f32 = 1.5;
const LANDS: f32 = 1.25;

/// The dot of a question that has its answer goes to the line of this answer. It waits for the user when it leaves and
/// belongs to Claude when it arrives. `to` is the name of the [`spot`](super::spot) of the line.
pub fn answer_dot(from: Bounds<Pixels>, to: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    let (to, center) = (to.into(), from.center());
    let start = (f32::from(center.x) - DOT / 2., f32::from(center.y) - DOT / 2.);
    let mut last = None;
    let draw = move |painter: &mut Painter, _: f32, part: f32| {
        last = painter.spot(&to).or(last);
        let end = last.map_or(start, |line| (f32::from(line.origin.x) + ICON.0, f32::from(line.origin.y) + ICON.1));
        let way = smooth(0., 1., (part / ARRIVES).min(1.));
        let (x, y) = (mix(start.0, end.0, way), mix(start.1, end.1, way));
        let (colors, light) = (painter.colors(), 1. - ((part - 0.8) / 0.2).max(0.));
        let cells = (DOT / CELL) as i32;
        for row in 0..cells {
            for column in 0..cells {
                let is_claude = way * 1.7 - 0.2 > fine(column, row);
                let color = if is_claude { colors.claude } else { colors.signal };
                painter.square(x + column as f32 * CELL, y + row as f32 * CELL, CELL, color, light);
            }
        }
    };
    toss(FLIES, draw, |_, _| {}, window, cx);
}

/// The lines of the messages turn into points, and a part of them makes the lines of the summary. `to` has the names of
/// the [`spot`](super::spot)s of its texts.
pub fn packs_into(lines: &[TextLine], to: Vec<SharedString>, window: &mut Window, cx: &mut App) {
    let wide: f32 = lines.iter().map(|line| line.width).sum();
    let count = lines.len().max(1) as f32;
    let left = lines.iter().map(|line| line.x).fold(f32::INFINITY, f32::min);
    let along = |line: TextLine, row: usize, step: f32| {
        let columns = (0..(line.width / step) as i32).filter(move |at| hash(at / 4, row as i32) > 0.12);
        columns.map(move |at| (line.x + at as f32 * step, line.y + line.height / 2. - 1.))
    };
    let step = (wide / POINTS as f32).max(POINT + 1.);
    let mut points: Vec<Packed> = lines
        .iter()
        .enumerate()
        .flat_map(|(row, line)| {
            let waits = 0.1 + row as f32 / count * 0.4;
            along(*line, row, step).map(move |from| Packed { from, waits: waits + (from.0 - left) * 0.0003, to: None })
        })
        .collect();
    // The points that stay come from the whole page.
    points.sort_by(|one, two| mixed(one.from).total_cmp(&mixed(two.from)));
    let mut waits = true;
    let draw = move |painter: &mut Painter, t: f32, _: f32| {
        if waits && let Some(texts) = to.iter().map(|name| painter.spot(name)).collect::<Option<Vec<_>>>() {
            waits = false;
            let mut places: Vec<_> = texts
                .into_iter()
                .flat_map(text_lines)
                .enumerate()
                .flat_map(|(row, line)| along(line, row, POINT + 1.))
                .collect();
            places.sort_by(|one, two| mixed(*one).total_cmp(&mixed(*two)));
            points.iter_mut().zip(places).for_each(|(point, place)| point.to = Some(place));
        }
        let c = painter.colors();
        let fades = 1. - ((t - LANDS) / 0.2).clamp(0., 1.);
        for point in &points {
            let way = ((t - point.waits) / if point.to.is_some() { 0.62 } else { 0.26 }).clamp(0., 1.);
            let (color, light, (x, y)) = match point.to {
                Some(to) => {
                    let done = smooth(0., 1., way);
                    let color = if way >= 1. {
                        c.text
                    } else if way > 0. {
                        c.claude
                    } else {
                        c.text_soft
                    };
                    (
                        color,
                        mix(0.55, 0.95, way) * fades,
                        (mix(point.from.0, to.0, done), mix(point.from.1, to.1, done)),
                    )
                }
                None => (c.text_soft, 0.55 * (1. - way), point.from),
            };
            if light > 0.03 {
                painter.square(x.round(), y.round(), POINT, color, light);
            }
        }
    };
    toss(PACKS, draw, |_, _| {}, window, cx);
}

/// A point of a message: when it leaves, and its place in the summary.
struct Packed {
    from: (f32, f32),
    waits: f32,
    to: Option<(f32, f32)>,
}

fn mixed((x, y): (f32, f32)) -> f32 {
    hash(x as i32, y as i32)
}

/// The lines of a text from its place. The last one of several is shorter.
fn text_lines(text: Bounds<Pixels>) -> impl Iterator<Item = TextLine> {
    let (left, top, width) = (f32::from(text.left()), f32::from(text.top()), f32::from(text.size.width));
    let count = (f32::from(text.size.height) / TEXT_LINE).round().max(1.) as usize;
    let height = f32::from(text.size.height) / count as f32;
    (0..count).map(move |at| {
        let part = if at + 1 == count && count > 1 { 0.6 } else { 1. };
        TextLine { x: left, y: top + at as f32 * height, width: width * part, height }
    })
}
