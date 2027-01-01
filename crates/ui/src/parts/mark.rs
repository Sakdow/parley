//! The mark of the app: an owl whose eyes are two waves. The left one is the voice of the user, and the right one the
//! voice of Claude.

use crate::{
    Edition, Layout as _, PRODUCT, Tokens as _, Type as _,
    pixel::{
        Points,
        owl::{MarkDrawing, MarkFacts, Mood, Shape, Works, WorksFacts},
    },
};
use gpui_kit::{App, Div, ElementId, Hsla, Window, div, prelude::*, px};
use std::panic::Location;

/// The mark, at about this height in pixels. A square of the owl is a whole number of pixels.
#[derive(IntoElement)]
pub struct Mark {
    id: ElementId,
    size: f32,
    mood: Mood,
    alone: bool,
    edition: Option<Edition>,
}

impl Mark {
    #[track_caller]
    pub fn new(size: f32) -> Self {
        let id = ElementId::CodeLocation(*Location::caller());
        Self { id, size, mood: Mood::Awake, alone: false, edition: None }
    }

    pub fn mood(mut self, mood: Mood) -> Self {
        self.mood = mood;
        self
    }

    /// The id comes from the line of code. Two marks of one line and one size need an id, or a parent with an id.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// The engine does not answer: the half of Claude goes away.
    pub fn alone(mut self, alone: bool) -> Self {
        self.alone = alone;
        self
    }

    /// The mark of this build, whatever build runs.
    pub fn edition(mut self, edition: Edition) -> Self {
        self.edition = Some(edition);
        self
    }
}

impl RenderOnce for Mark {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let shape = Shape::of_height(self.size);
        let facts = MarkFacts { shape, mood: self.mood, alone: self.alone, edition: self.edition };
        Points::<MarkDrawing>::new((self.id, shape.cell.to_string()), facts)
    }
}

/// The mark and the name of the app. A build for development adds a badge.
#[derive(IntoElement)]
pub struct Wordmark {
    id: ElementId,
    size: f32,
    stacked: bool,
    edition: Option<Edition>,
}

impl Wordmark {
    /// `size` is the height of the mark. The name follows it.
    #[track_caller]
    pub fn new(size: f32) -> Self {
        Self { id: ElementId::CodeLocation(*Location::caller()), size, stacked: false, edition: None }
    }

    /// The name under the mark: the first page and the window "About".
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }

    pub fn edition(mut self, edition: Edition) -> Self {
        self.edition = Some(edition);
        self
    }
}

impl RenderOnce for Wordmark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let edition = self.edition.unwrap_or_else(|| Edition::of(cx));
        let text = if self.stacked { self.size * 0.52 } else { self.size };
        let name = div().type_brand(text).text_color(c.text).child(PRODUCT.to_lowercase());
        let badge = (edition == Edition::Dev).then(|| dev_badge(cx));
        let name = div().row().gap(px(6.)).child(name).children(badge);
        div()
            .flex()
            .items_center()
            .when_else(self.stacked, |el| el.flex_col().gap(px(self.size * 0.2)), |el| el.gap(px(self.size * 0.3)))
            .child(Mark { id: self.id, ..Mark::new(self.size).edition(edition) })
            .child(name)
    }
}

/// The mark in the top bar, where the owl of the opening lands. Until then, only its place is there.
pub fn mark_home(mark: impl IntoElement, is_there: bool) -> Div {
    let mark = div().when(!is_there, |el| el.opacity(0.)).child(mark);
    div().relative().child(mark).child(crate::pixel::spot(crate::pixel::HOME))
}

/// Beside the mark of a build for development.
pub fn dev_badge(cx: &App) -> gpui_kit::Div {
    let c = cx.colors();
    div()
        .flex_none()
        .px(px(5.))
        .rounded_full()
        .bg(c.dev_build)
        .text_color(c.on_inverse)
        .type_key()
        .font_weight(gpui_kit::FontWeight::BOLD)
        .child("DEV")
}

/// Claude at work: a wave of light crosses a small grid of squares.
#[derive(IntoElement)]
pub struct Waves {
    id: ElementId,
    size: f32,
    held: bool,
    quiet: Option<Hsla>,
}

impl Waves {
    #[track_caller]
    pub fn new() -> Self {
        Self { id: ElementId::CodeLocation(*Location::caller()), size: 14., held: false, quiet: None }
    }

    /// The id comes from the line of code. Two signs of one line and one size need an id, or a parent with an id.
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }

    /// The side of the box around the squares.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The work is on pause: the wave stops and leaves two bars.
    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }

    /// Claude wrote this and is not at work: the squares stand still, in this color.
    pub fn quiet(mut self, color: Hsla) -> Self {
        self.quiet = Some(color);
        self
    }
}

impl Default for Waves {
    #[track_caller]
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Waves {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let cell = if self.size < 15. { 3 } else { ((self.size + 1.) / 3.) as i32 - 1 };
        let margin = ((self.size - (cell * 3 + 2) as f32) / 2.).floor();
        let facts = WorksFacts { cell, held: self.held, frozen: self.quiet.is_some(), color: self.quiet };
        div()
            .flex_none()
            .size(px(self.size))
            .pt(px(margin))
            .pl(px(margin))
            .child(Points::<Works>::new((self.id, cell.to_string()), facts))
    }
}
