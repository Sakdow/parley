//! The mark of the app: two voices that send waves to each other. The user is on the left, and Claude is on the
//! right.

use crate::{Edition, Layout as _, PRODUCT, Tokens as _, Type as _, motion};
use gpui_kit::{App, Easing, Hsla, TimedTransformation, Transformation, Window, div, prelude::*, px, svg};
use std::time::Duration;

/// Under this size the mark has two waves on each side, with a thicker line.
const SMALL: f32 = 32.;
/// The waves go out and come back in this time.
const WAVES: Duration = Duration::from_millis(1600);
/// A wave: its two sides, and its light at both ends of the motion.
type Layer = ([&'static str; 2], f32, f32, Easing);

/// From the source to the middle: the near wave lights first, the far one last. The far waves cross in the middle.
const LAYERS: [Layer; 3] = [
    (["brand/wave_you_1.svg", "brand/wave_claude_1.svg"], 0.3, 1., Easing::EaseOutQuint),
    (["brand/wave_you_2.svg", "brand/wave_claude_2.svg"], 0.12, 0.9, Easing::EaseInOut),
    (["brand/wave_you_3.svg", "brand/wave_claude_3.svg"], 0., 0.75, Easing::Quadratic),
];
const DOTS: [&str; 2] = ["brand/wave_you_dot.svg", "brand/wave_claude_dot.svg"];

/// Under this size three waves on each side make one blur, so a wait has two thicker ones.
const SMALL_WAVES: f32 = 20.;
const SMALL_LAYERS: [Layer; 2] = [
    (["brand/wave_small_you_1.svg", "brand/wave_small_claude_1.svg"], 0.3, 1., Easing::EaseOutQuint),
    (["brand/wave_small_you_2.svg", "brand/wave_small_claude_2.svg"], 0., 0.8, Easing::Quadratic),
];
const SMALL_DOTS: [&str; 2] = ["brand/wave_small_you_dot.svg", "brand/wave_small_claude_dot.svg"];

/// The color of each voice. A build for development gives Claude another color.
fn voices(edition: Edition, you: Hsla, cx: &App) -> (Hsla, Hsla) {
    let c = cx.colors();
    (you, if edition == Edition::Dev { c.dev_build } else { c.claude })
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
        let (you, claude) = voices(edition, cx.colors().text, cx);
        let (left, right) = match self.size <= SMALL {
            true => ("brand/you_small.svg", "brand/claude_small.svg"),
            false => ("brand/you.svg", "brand/claude.svg"),
        };
        div()
            .relative()
            .flex_none()
            .size(px(self.size))
            .child(layer(left, self.size, you))
            .child(layer(right, self.size, claude))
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

    /// The name under the mark: the first page and the window « À propos ».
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

/// A wait. The two voices send waves that meet in the middle. The graphics card lights the waves, so a wait costs
/// no layout and no render of the page.
#[derive(IntoElement)]
pub struct Waves {
    size: f32,
}

impl Waves {
    pub fn new() -> Self {
        Self { size: 14. }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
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
        let (you, claude) = voices(Edition::of(cx), cx.colors().text_soft, cx);
        let still = motion::is_still(cx);
        let size = self.size;
        let (dots, layers): ([&str; 2], &[Layer]) = match size <= SMALL_WAVES {
            true => (SMALL_DOTS, &SMALL_LAYERS),
            false => (DOTS, &LAYERS),
        };
        let waves = layers.iter().flat_map(|&([left, right], low, high, easing)| {
            [(left, you), (right, claude)].map(|(path, color)| {
                let wave = layer(path, size, color);
                match still {
                    true => wave.with_transformation(Transformation::alpha(high * 0.6)),
                    false => wave.with_timed_transformation(
                        TimedTransformation::new(WAVES)
                            .from(Transformation::alpha(low))
                            .to(Transformation::alpha(high))
                            .with_alpha_easing(easing)
                            .alternate()
                            .with_max_fps(30.),
                    ),
                }
            })
        });
        div()
            .relative()
            .flex_none()
            .size(px(size))
            .child(layer(dots[0], size, you))
            .child(layer(dots[1], size, claude))
            .children(waves)
    }
}
