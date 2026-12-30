//! Where the drawing of a map is on its surface.

use super::MAP_PART;

const SMALLEST: f32 = 0.35;
const LARGEST: f32 = 2.2;
/// A drawing that fits stays readable, so a large one goes out of the surface.
const READABLE: f32 = 0.78;
/// The card beside a drawing says its texts again, so the drawing can be smaller. On a small surface too.
const READABLE_SMALL: f32 = 0.68;
const FEW: usize = 4;
const LEFT: f32 = 28.;
/// The width that the card at the right covers, with its margins.
const CARD: f32 = 372.;
/// A smaller surface has no room for a drawing beside the card.
const WIDE: f32 = 760.;
/// A smaller surface has no room for one part beside the card.
const NARROW: f32 = CARD + 200.;
/// The list of the changes takes too much of a smaller surface, so it folds.
pub const MAP_WIDE: f32 = 860.;
/// The height of the controls at the top, and the height under the list of the changes.
const UNDER_TOOLS: f32 = 78.;
const UNDER_LIST: f32 = 150.;
/// The scale and the legend, over the bar.
const FOOT: f32 = 46.;

/// The place of the origin of the drawing on the surface, and its scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapCamera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

/// The surface that a drawing can take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MapPage {
    pub width: f32,
    pub height: f32,
    /// The height that the bar at the bottom covers.
    pub low: f32,
}

impl MapCamera {
    /// Shows all the parts. `beside` leaves the room of the card.
    pub fn fit(parts: &[(f32, f32)], page: MapPage, beside: bool) -> Option<Self> {
        let (left, top, right, bottom) = limits(parts)?;
        let (wide, tall) = (right - left, bottom - top);
        let has_card = beside && page.width >= WIDE;
        let room = page.width - if has_card { CARD + LEFT } else { 2. * LEFT };
        let above = if beside || page.width < MAP_WIDE { UNDER_TOOLS } else { UNDER_LIST };
        let high = page.height - above - page.low - FOOT;
        let least = match parts.len() {
            0..FEW => 1.,
            _ if beside || page.width < MAP_WIDE => READABLE_SMALL,
            _ => READABLE,
        };
        let most = if beside { 1.25 } else { 1.15 };
        let zoom = (room / wide).min(high / tall).clamp(least, most);
        Some(Self {
            x: (LEFT + ((room - wide * zoom) / 2.).max(0.) - left * zoom).round(),
            y: (above + ((high - tall * zoom) / 2.4).max(0.) - top * zoom).round(),
            zoom,
        })
    }

    /// The point of the drawing under `at` stays there.
    pub fn zoomed(self, by: f32, at: (f32, f32)) -> Self {
        let zoom = (self.zoom * by).clamp(SMALLEST, LARGEST);
        let keep = |at: f32, start: f32| at - (at - start) * zoom / self.zoom;
        Self { x: keep(at.0, self.x), y: keep(at.1, self.y), zoom }
    }

    pub fn moved(self, x: f32, y: f32) -> Self {
        Self { x: self.x + x, y: self.y + y, ..self }
    }

    /// All the parts are on the surface, beside the card.
    pub fn shows(&self, parts: &[(f32, f32)], page: MapPage) -> bool {
        let Some((left, top, right, bottom)) = limits(parts) else { return true };
        let side = if page.width >= NARROW { CARD } else { 20. };
        let ((left, top), (right, bottom)) = (self.on_page(left, top), self.on_page(right, bottom));
        left >= 20. && top >= 60. && right <= page.width - side && bottom <= page.height - page.low - FOOT
    }

    /// The smallest move that shows all the parts beside the card. `None` if they do not fit at this scale.
    pub fn reached(self, parts: &[(f32, f32)], page: MapPage) -> Option<Self> {
        let (left, top, right, bottom) = limits(parts)?;
        let side = if page.width >= NARROW { CARD } else { LEFT };
        let ((left, top), (right, bottom)) = (self.on_page(left, top), self.on_page(right, bottom));
        let shift = |start: f32, end: f32, least: f32, most: f32| {
            let is_small = end - start <= most - least;
            is_small.then(|| (least - start).max(0.) + (most - end).min(0.))
        };
        let x = shift(left, right, LEFT, page.width - side)?;
        let y = shift(top, bottom, UNDER_TOOLS, page.height - page.low - FOOT)?;
        Some(self.moved(x, y))
    }

    pub fn between(self, end: Self, part: f32) -> Self {
        let mix = |from: f32, to: f32| from + (to - from) * part;
        Self { x: mix(self.x, end.x), y: mix(self.y, end.y), zoom: mix(self.zoom, end.zoom) }
    }

    pub(super) fn on_page(&self, x: f32, y: f32) -> (f32, f32) {
        (x * self.zoom + self.x, y * self.zoom + self.y)
    }
}

/// The left, the top, the right and the bottom of all the parts.
fn limits(parts: &[(f32, f32)]) -> Option<(f32, f32, f32, f32)> {
    let (first, others) = parts.split_first()?;
    let start = (first.0, first.1, first.0, first.1);
    let (left, top, right, bottom) = others
        .iter()
        .fold(start, |(left, top, right, bottom), (x, y)| (left.min(*x), top.min(*y), right.max(*x), bottom.max(*y)));
    Some((left, top, right + MAP_PART.0, bottom + MAP_PART.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: MapPage = MapPage { width: 1172., height: 740., low: 60. };

    #[test]
    fn a_small_drawing_keeps_the_size_of_its_text() {
        let camera = MapCamera::fit(&[(0., 0.), (290., 0.)], PAGE, false).expect("two parts");
        assert!((camera.zoom - 1.15).abs() < 0.001, "{camera:?}");
        let large: Vec<_> = (0..40).map(|at| ((at % 8) as f32 * 290., (at / 8) as f32 * 135.)).collect();
        let camera = MapCamera::fit(&large, PAGE, false).expect("many parts");
        assert_eq!((camera.zoom, camera.x), (READABLE, LEFT), "it starts at the left and goes out at the right");
        assert_eq!(MapCamera::fit(&[], PAGE, false), None);
    }

    #[test]
    fn the_card_covers_no_part_of_a_selection() {
        let parts = [(0., 0.), (290., 0.), (290., 135.)];
        let camera = MapCamera::fit(&parts, PAGE, true).expect("three parts");
        assert!(camera.shows(&parts, PAGE), "{camera:?}");
        assert!(!camera.moved(400., 0.).shows(&parts, PAGE));
    }

    #[test]
    fn a_part_under_the_card_moves_beside_it_and_keeps_its_scale() {
        let camera = MapCamera { x: 28., y: 200., zoom: 1. };
        let parts = [(700., 100.), (700., 235.)];
        assert!(!camera.shows(&parts, PAGE));
        let moved = camera.reached(&parts, PAGE).expect("the parts fit");
        assert_eq!((moved.zoom, moved.y, moved.x), (1., 200., 28. - (928. - 800.)));
        assert!(moved.shows(&parts, PAGE));
        assert_eq!(moved.reached(&parts, PAGE), Some(moved), "it does not move again");
        assert_eq!(camera.reached(&[(0., 0.), (870., 0.)], PAGE), None);
    }

    #[test]
    fn the_wheel_zooms_around_the_pointer() {
        let camera = MapCamera { x: 40., y: 10., zoom: 1. };
        let near = camera.zoomed(1.5, (240., 110.));
        assert_eq!(near.on_page(200., 100.), (240., 110.));
        assert_eq!(camera.zoomed(100., (0., 0.)).zoom, LARGEST);
        assert_eq!(camera.zoomed(0.001, (0., 0.)).zoom, SMALLEST);
    }
}
