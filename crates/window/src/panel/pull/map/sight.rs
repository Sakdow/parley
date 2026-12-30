//! What the user sees of the map: where the drawing is, and how it goes there.

use protocol::MapDepth;
use std::time::{Duration, Instant};
use ui::prelude::*;

const TRAVEL: Duration = Duration::from_millis(320);
/// A shorter move is a click.
const HELD: f32 = 4.;

/// What the drawing follows when the surface changes.
#[derive(Debug, Clone, PartialEq)]
pub enum Aim {
    All,
    /// Some parts, beside the card.
    Parts(Vec<usize>),
    /// The place that the user gave.
    Free,
}

pub struct Drag {
    start: Point<Pixels>,
    camera: MapCamera,
    pub has_moved: bool,
}

pub struct Sight {
    pub aim: Aim,
    pub drag: Option<Drag>,
    bounds: Option<Bounds<Pixels>>,
    camera: Option<MapCamera>,
    /// Where it comes from, and since when.
    from: Option<(MapCamera, Instant)>,
}

impl Default for Sight {
    fn default() -> Self {
        Self { aim: Aim::All, drag: None, bounds: None, camera: None, from: None }
    }
}

impl Sight {
    pub fn page(&self, low: f32) -> Option<MapPage> {
        let size = self.bounds?.size;
        Some(MapPage { width: size.width.into(), height: size.height.into(), low: low + 40. })
    }

    /// Tells whether the size is new.
    pub fn measure(&mut self, bounds: Bounds<Pixels>) -> bool {
        self.bounds.replace(bounds) != Some(bounds)
    }

    /// Where the drawing is now. A page without an animation goes on until it is at its place.
    pub fn now(&self, cx: &App) -> Option<MapCamera> {
        let end = self.camera?;
        let Some((start, since)) = self.from else { return Some(end) };
        let time = cx.background_executor().now().saturating_duration_since(since);
        let part = (time.as_secs_f32() / TRAVEL.as_secs_f32()).min(1.);
        Some(start.between(end, motion::ease_out(part)))
    }

    pub fn is_moving(&self, cx: &App) -> bool {
        self.from.is_some_and(|(_, since)| cx.background_executor().now().saturating_duration_since(since) < TRAVEL)
    }

    /// Goes to a place. `slowly` shows the way, so the eye follows the parts.
    pub fn go(&mut self, camera: MapCamera, slowly: bool, cx: &App) {
        let start = self.now(cx).filter(|start| slowly && *start != camera && !motion::is_still(cx));
        self.from = start.map(|start| (start, cx.background_executor().now()));
        self.camera = Some(camera);
    }

    pub fn zoom(&mut self, by: f32, at: Point<Pixels>, slowly: bool, cx: &App) {
        let (Some(camera), Some(bounds)) = (self.now(cx), self.bounds) else { return };
        let at = at - bounds.origin;
        self.aim = Aim::Free;
        self.go(camera.zoomed(by, (at.x.into(), at.y.into())), slowly, cx);
    }

    /// The middle of what the card does not cover.
    pub fn center(&self) -> Option<Point<Pixels>> {
        self.bounds.map(|bounds| {
            let right = if bounds.size.width > px(760.) { px(350.) } else { px(0.) };
            point(bounds.origin.x + (bounds.size.width - right) / 2., bounds.center().y)
        })
    }

    pub fn shift(&mut self, x: f32, y: f32, cx: &App) {
        let Some(camera) = self.now(cx) else { return };
        self.aim = Aim::Free;
        self.go(camera.moved(x, y), false, cx);
    }

    pub fn hold(&mut self, at: Point<Pixels>, cx: &App) {
        self.drag = self.now(cx).map(|camera| Drag { start: at, camera, has_moved: false });
    }

    /// The drawing follows the pointer.
    pub fn pull(&mut self, to: Point<Pixels>, cx: &App) {
        let Some(drag) = &mut self.drag else { return };
        let (x, y): (f32, f32) = ((to.x - drag.start.x).into(), (to.y - drag.start.y).into());
        drag.has_moved |= x.abs() + y.abs() > HELD;
        if drag.has_moved {
            let camera = drag.camera.moved(x, y);
            self.aim = Aim::Free;
            self.go(camera, false, cx);
        }
    }
}

/// The three levels, in the order of the control.
pub const DEPTHS: [(MapDepth, &str); 3] =
    [(MapDepth::Modules, "Modules"), (MapDepth::Files, "Files"), (MapDepth::Functions, "Functions")];
