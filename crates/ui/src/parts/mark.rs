//! The mark of the app: an owl made of two waves. The left one is the voice of the user, and the right one the voice
//! of Claude.

use crate::{Edition, Layout as _, PRODUCT, Tokens as _, Type as _, motion};
use gpui_kit::{App, Easing, Hsla, TimedTransformation, Transformation, Window, div, prelude::*, px, svg};
use std::time::Duration;

/// The waves go out and come back in this time.
const WAVES: Duration = Duration::from_millis(1600);
/// From the source out: the drawing, its light at both ends of the motion, and its rhythm. The near wave lights first.
const LAYERS: [(&str, f32, f32, Easing); 3] = [
    ("brand/wave_1.svg", 0.45, 1., Easing::EaseOutQuint),
    ("brand/wave_2.svg", 0.25, 1., Easing::EaseInOut),
    ("brand/wave_3.svg", 0.12, 0.9, Easing::Quadratic),
];

/// The voice of Claude in the mark. A build for development gives it another color.
fn claude(edition: Edition, cx: &App) -> Hsla {
    let c = cx.colors();
    if edition == Edition::Dev { c.dev_build } else { c.claude }
}

fn layer(path: &'static str, size: f32, color: Hsla) -> gpui_kit::Svg {
    svg().path(path).absolute().top_0().left_0().size(px(size)).text_color(color)
}

/// The mark, at a size in pixels.
#[derive(IntoElement)]
pub struct Mark {
    size: f32,
    edition: Option<Edition>,
}

impl Mark {
    pub fn new(size: f32) -> Self {
        Self { size, edition: None }
    }

    /// The mark of this build, whatever build runs.
    pub fn edition(mut self, edition: Edition) -> Self {
        self.edition = Some(edition);
        self
    }
}

impl RenderOnce for Mark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let edition = self.edition.unwrap_or_else(|| Edition::of(cx));
        div()
            .relative()
            .flex_none()
            .size(px(self.size))
            .child(layer("brand/you.svg", self.size, cx.colors().text))
            .child(layer("brand/claude.svg", self.size, claude(edition, cx)))
    }
}

/// The mark and the name of the app. A build for development adds a badge.
#[derive(IntoElement)]
pub struct Wordmark {
    size: f32,
    stacked: bool,
    edition: Option<Edition>,
}

impl Wordmark {
    /// `size` is the size of the mark. The name follows it.
    pub fn new(size: f32) -> Self {
        Self { size, stacked: false, edition: None }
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
            .child(Mark::new(self.size).edition(edition))
            .child(name)
    }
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

/// Claude at work: its waves go out. The graphics card lights them, so a wait costs no layout and no render of the page.
#[derive(IntoElement)]
pub struct Waves {
    size: f32,
    quiet: Option<Hsla>,
}

impl Waves {
    pub fn new() -> Self {
        Self { size: 14., quiet: None }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Claude wrote this and is not at work: the waves stand still, in this color.
    pub fn quiet(mut self, color: Hsla) -> Self {
        self.quiet = Some(color);
        self
    }
}

impl Default for Waves {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Waves {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.quiet.unwrap_or(cx.colors().claude);
        let still = self.quiet.is_some() || motion::is_still(cx);
        div().relative().flex_none().size(px(self.size)).children(LAYERS.map(|(path, low, high, easing)| {
            let wave = layer(path, self.size, color);
            match still {
                true => wave.with_transformation(Transformation::alpha(high * 0.7)),
                false => wave.with_timed_transformation(
                    TimedTransformation::new(WAVES)
                        .from(Transformation::alpha(low))
                        .to(Transformation::alpha(high))
                        .with_alpha_easing(easing)
                        .alternate()
                        .with_max_fps(30.),
                ),
            }
        }))
    }
}
