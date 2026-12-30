//! The face of an agent. Its shape says what the agent does. Its eyes are open while it works, and shut at rest. Nothing
//! else in the app has eyes.

use crate::Tokens as _;
use gpui_kit::{App, Hsla, Window, div, prelude::*, px, svg};

/// The side of the drawing. The eyes of all the shapes are in one file, around the center of this square.
const SIDE: f32 = 32.;
const REST: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaceShape {
    Planner,
    Lead,
    Writer,
    Tester,
    Reader,
    Reviewer,
    Box,
    Ghost,
    Star,
}

impl FaceShape {
    /// In the order of the picker.
    pub const ALL: [Self; 9] = [
        Self::Planner,
        Self::Lead,
        Self::Writer,
        Self::Tester,
        Self::Reader,
        Self::Reviewer,
        Self::Box,
        Self::Ghost,
        Self::Star,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Planner => "Pentagon",
            Self::Lead => "Circle",
            Self::Writer => "Page",
            Self::Tester => "Flask",
            Self::Reader => "Bag",
            Self::Reviewer => "Shield",
            Self::Box => "Square",
            Self::Ghost => "Ghost",
            Self::Star => "Star",
        }
    }

    fn file(self) -> &'static str {
        match self {
            Self::Planner => "brand/face_planner.svg",
            Self::Lead => "brand/face_lead.svg",
            Self::Writer => "brand/face_writer.svg",
            Self::Tester => "brand/face_tester.svg",
            Self::Reader => "brand/face_reader.svg",
            Self::Reviewer => "brand/face_reviewer.svg",
            Self::Box => "brand/face_box.svg",
            Self::Ghost => "brand/face_ghost.svg",
            Self::Star => "brand/face_star.svg",
        }
    }

    /// The shape alone, in one color, for a choice.
    pub(crate) fn drawing(self, side: f32, color: Hsla) -> gpui_kit::Svg {
        svg().path(self.file()).flex_none().size(px(side)).text_color(color)
    }

    /// The move of the eyes from the center of the square.
    fn eyes(self) -> (f32, f32) {
        match self {
            Self::Planner | Self::Reader => (0., 1.),
            Self::Lead | Self::Ghost => (0., -1.),
            Self::Writer => (-1., 1.),
            Self::Tester => (0., 5.),
            Self::Reviewer => (0., -2.),
            Self::Box | Self::Star => (0., 0.),
        }
    }
}

#[derive(Clone, IntoElement)]
pub struct AgentFace {
    shape: FaceShape,
    hue: Option<usize>,
    size: f32,
    awake: bool,
}

impl AgentFace {
    /// `hue` is a place among the hues of the palette. Without it, the face is grey.
    pub fn new(shape: FaceShape, hue: Option<usize>) -> Self {
        Self { shape, hue, size: 26., awake: true }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The eyes of an agent that does not work are shut.
    pub fn awake(mut self, awake: bool) -> Self {
        self.awake = awake;
        self
    }

    fn body(&self, cx: &App) -> Hsla {
        let c = cx.colors();
        self.hue.map_or(c.face, |hue| c.face.blend(c.hues.at(hue).opacity(0.58)))
    }
}

impl RenderOnce for AgentFace {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let layer = |path: &'static str, color: Hsla| {
            svg().path(path).absolute().top_0().left_0().size(px(self.size)).text_color(color)
        };
        let scale = self.size / SIDE;
        let (x, y) = self.shape.eyes();
        let eyes = if self.awake { "brand/face_eyes.svg" } else { "brand/face_shut.svg" };
        let eyes = layer(eyes, cx.colors().eyes).left(px(x * scale)).top(px(y * scale));
        div()
            .relative()
            .flex_none()
            .size(px(self.size))
            .when(!self.awake, |el| el.opacity(REST))
            .child(layer(self.shape.file(), self.body(cx)))
            .child(eyes)
    }
}
