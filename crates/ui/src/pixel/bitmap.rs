//! A picture made of points, and the numbers that every drawing of points needs.

use gpui_kit::{Hsla, Rgba};

/// A color as the three bytes of a point.
pub type Ink = [u8; 3];

/// The bytes of a color. Its opacity goes to the drawing, point by point.
pub fn ink(color: Hsla) -> Ink {
    let Rgba { r, g, b, .. } = color.into();
    [r, g, b].map(|part| (part.clamp(0., 1.) * 255.).round() as u8)
}

/// `part` goes from 0 (all of `a`) to 1 (all of `b`).
pub fn blend(a: Ink, b: Ink, part: f32) -> Ink {
    std::array::from_fn(|at| mix(f32::from(a[at]), f32::from(b[at]), part.clamp(0., 1.)).round() as u8)
}

pub fn mix(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

/// From 0 at `from` to 1 at `to`, without a corner at each end.
pub fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// A number from 0 to 1 that is the same for the same place.
pub fn hash(x: i32, y: i32) -> f32 {
    let mut h = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263));
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1_274_126_177);
    ((h as u32) ^ ((h as u32) >> 16)) as f32 / 4_294_967_296.
}

/// A soft surface from 0 to 1, with one hill for each unit.
pub fn noise(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let (u, v) = (smooth(0., 1., x - left), smooth(0., 1., y - top));
    let (left, top) = (left as i32, top as i32);
    let above = mix(hash(left, top), hash(left + 1, top), u);
    let below = mix(hash(left, top + 1), hash(left + 1, top + 1), u);
    mix(above, below, v)
}

/// The same surface with smaller hills on the large ones.
pub fn rough(x: f32, y: f32) -> f32 {
    noise(x, y) * 0.55 + noise(x * 2.1 + 7., y * 2.1) * 0.3 + noise(x * 4.3, y * 4.3 + 3.) * 0.15
}

const COARSE: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
pub(super) const FINE: [u8; 64] = [
    0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30,
    54, 22, 3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23,
    61, 29, 53, 21,
];

/// The light above which the point at this place shows, on a grid of 4 by 4.
pub fn coarse(x: i32, y: i32) -> f32 {
    (f32::from(COARSE[(y.rem_euclid(4) * 4 + x.rem_euclid(4)) as usize]) + 0.5) / 16.
}

/// The same on a grid of 8 by 8, for a large surface.
pub fn fine(x: i32, y: i32) -> f32 {
    (f32::from(FINE[(y.rem_euclid(8) * 8 + x.rem_euclid(8)) as usize]) + 0.5) / 64.
}

/// A wave of points goes over a surface from the left. `line` is where it is, and the points mix on `deep` points
/// behind it. True for a point that the wave already took.
pub fn front(x: i32, y: i32, line: f32, deep: f32) -> bool {
    let part = (line - x as f32) / deep;
    part >= 1. || (part > 0. && part > fine(x / 3 + 3, y / 3 + 1))
}

/// A picture of points. Each point is one pixel of the page, whatever the density of the screen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bitmap {
    width: usize,
    height: usize,
    /// Red, green, blue and opacity of each point, line after line.
    data: Vec<u8>,
}

impl Bitmap {
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height, data: vec![0; width * height * 4] }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub fn clear(&mut self) {
        self.data.fill(0);
    }

    /// Changes the size and empties the picture.
    pub(super) fn reset(&mut self, width: usize, height: usize) {
        (self.width, self.height) = (width, height);
        self.data.clear();
        self.data.resize(width * height * 4, 0);
    }

    /// All the points, four bytes for each.
    pub fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Puts one point. A place outside the picture does nothing.
    pub fn set(&mut self, x: i32, y: i32, color: Ink, opacity: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let at = (y as usize * self.width + x as usize) * 4;
        self.data[at..at + 3].copy_from_slice(&color);
        self.data[at + 3] = (opacity.clamp(0., 1.) * 255.).round() as u8;
    }

    /// Puts a square of points.
    pub fn square(&mut self, x: i32, y: i32, side: i32, color: Ink, opacity: f32) {
        self.fill(x, y, side, side, color, opacity);
    }

    pub fn fill(&mut self, x: i32, y: i32, width: i32, height: i32, color: Ink, opacity: f32) {
        for line in y..y + height {
            for column in x..x + width {
                self.set(column, line, color, opacity);
            }
        }
    }

    /// Mixes a square of a color into points that are already there.
    pub fn tint(&mut self, x: i32, y: i32, side: i32, color: Ink, part: f32) {
        for line in y.max(0)..(y + side).min(self.height as i32) {
            for column in x.max(0)..(x + side).min(self.width as i32) {
                let at = (line as usize * self.width + column as usize) * 4;
                for (own, new) in self.data[at..at + 3].iter_mut().zip(color) {
                    *own = mix(f32::from(*own), f32::from(new), part.clamp(0., 1.)).round() as u8;
                }
            }
        }
    }

    /// The opacity of a point, from 0 to 1. Outside the picture there is nothing.
    pub fn opacity(&self, x: i32, y: i32) -> f32 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return 0.;
        }
        f32::from(self.data[(y as usize * self.width + x as usize) * 4 + 3]) / 255.
    }

    /// The picture for the graphics card: `width` by `height` pixels of the screen, blue first. A point keeps its hard
    /// edges at each density.
    pub(super) fn scaled(&self, width: usize, height: usize) -> Vec<u8> {
        let mut out = vec![0; width * height * 4];
        if self.width == 0 || self.height == 0 {
            return out;
        }
        for (y, line) in out.chunks_exact_mut((width * 4).max(1)).enumerate() {
            let from = (y * self.height / height) * self.width * 4;
            for (x, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let at = from + (x * self.width / width) * 4;
                pixel.copy_from_slice(&[self.data[at + 2], self.data[at + 1], self.data[at], self.data[at + 3]]);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_outside_the_picture_changes_nothing() {
        let mut picture = Bitmap::new(2, 2);
        picture.fill(-1, -1, 2, 2, [9, 8, 7], 1.);
        assert_eq!(picture.opacity(0, 0), 1.);
        assert_eq!(picture.opacity(1, 0) + picture.opacity(0, 1) + picture.opacity(5, 5), 0.);
    }

    #[test]
    fn a_dense_screen_gets_the_same_points_with_hard_edges() {
        let mut picture = Bitmap::new(2, 1);
        picture.set(1, 0, [1, 2, 3], 1.);
        assert_eq!(picture.scaled(2, 1), [0, 0, 0, 0, 3, 2, 1, 255]);
        let dense = picture.scaled(4, 2);
        assert_eq!(dense[8..16], [3, 2, 1, 255, 3, 2, 1, 255]);
        assert_eq!(dense[..8], [0; 8]);
    }

    #[test]
    fn the_screen_of_points_lights_each_step_once() {
        let half = (0..64).filter(|at| fine(at % 8, at / 8) < 0.5).count();
        assert_eq!(half, 32);
        assert_eq!((0..16).filter(|at| coarse(at % 4, at / 4) < 0.25).count(), 4);
        assert_eq!(coarse(-1, -1), coarse(3, 3));
    }

    #[test]
    fn a_place_has_always_the_same_number() {
        assert_eq!(hash(3, 7), hash(3, 7));
        assert!((0..500).all(|at| (0.0..1.).contains(&hash(at, -at))));
    }
}
