//! Lines of dashes. A window sorts all its squares at each frame, and a page with many lines has thousands of dashes. So
//! a line is a few pictures of dashes side by side.

use super::{
    Bitmap, ink,
    view::{card, grid},
};
use gpui_kit::{App, Bounds, ContentMask, Corners, Global, Hsla, RenderImage, Window, point, px};
use std::{collections::HashMap, sync::Arc};

/// The length of one picture, in points. Each step of a line divides it, so the pictures join.
const LONG: usize = 240;

/// The size of a dash and the points from a dash to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Dashes {
    pub width: usize,
    pub height: usize,
    pub step: usize,
    /// The line goes down. Else it goes to the right.
    pub down: bool,
}

impl Dashes {
    fn picture(self, color: Hsla) -> Bitmap {
        let mut picture = if self.down { Bitmap::new(self.width, LONG) } else { Bitmap::new(LONG, self.height) };
        for at in (0..LONG).step_by(self.step.max(1)) {
            let (x, y) = if self.down { (0, at) } else { (at, 0) };
            picture.fill(x as i32, y as i32, self.width as i32, self.height as i32, ink(color), color.a);
        }
        picture
    }

    /// Paints a line from the corner of its first dash, `length` points long. The window gets only the part that shows.
    pub fn paint(self, (x, y): (f32, f32), length: f32, color: Hsla, window: &mut Window, cx: &mut App) {
        let (wide, high) = if self.down { (self.width as f32, length) } else { (length, self.height as f32) };
        let line = Bounds::new(point(px(x), px(y)), gpui_kit::size(px(wide), px(high)));
        let seen = window.content_mask().bounds.intersect(&line);
        if seen.size.width <= px(0.) || seen.size.height <= px(0.) {
            return;
        }
        let (start, from, to) = if self.down { (y, seen.top(), seen.bottom()) } else { (x, seen.left(), seen.right()) };
        let scale = window.scale_factor();
        let picture = self.kept(color, scale, cx);
        let size = picture.size(0).map(|side| px(side.0 as f32 / scale));
        let long = LONG as f32;
        let mut at = start + ((f32::from(from) - start) / long).floor() * long;
        window.with_content_mask(Some(ContentMask { bounds: line }), |window| {
            while px(at) < to {
                let corner = if self.down { point(px(x), px(at)) } else { point(px(at), px(y)) };
                let place = Bounds::new(grid(corner, window), size);
                if let Err(error) = window.paint_image(place, place, Corners::default(), picture.clone(), 0, false) {
                    tracing::debug!(%error, "a part of a line of dashes was not painted");
                }
                at += long;
            }
        });
    }

    fn kept(self, color: Hsla, scale: f32, cx: &mut App) -> Arc<RenderImage> {
        let key = (self, ink(color), color.a.to_bits(), scale.to_bits());
        let kept = &mut cx.default_global::<Kept>().0;
        kept.entry(key).or_insert_with(|| card(&self.picture(color), scale)).clone()
    }
}

type Key = (Dashes, super::Ink, u32, u32);

/// One picture for each kind of line, color and density of the screen.
#[derive(Default)]
struct Kept(HashMap<Key, Arc<RenderImage>>);

impl Global for Kept {}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::black;

    #[test]
    fn a_picture_has_dashes_and_joins_the_next_one() {
        let shows = |line: Dashes, count: usize| -> Vec<bool> {
            let picture = line.picture(black());
            let place = |at: usize| if line.down { (0, at as i32) } else { (at as i32, 0) };
            (0..count).map(|at| place(at % LONG)).map(|(x, y)| picture.opacity(x, y) > 0.).collect()
        };
        let across = shows(Dashes { width: 4, height: 1, step: 6, down: false }, LONG + 6);
        assert_eq!(across[..6], [true, true, true, true, false, false]);
        assert_eq!(across[LONG - 6..LONG], across[LONG..]);
        let down = shows(Dashes { width: 1, height: 2, step: 6, down: true }, LONG + 6);
        assert_eq!(down[..6], [true, true, false, false, false, false]);
        assert_eq!(down[LONG - 6..LONG], down[LONG..]);
    }
}
