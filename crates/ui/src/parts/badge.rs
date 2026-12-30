//! The small marks in a hue that tell things apart: a person, a repository, the kind of change of a file. A mark
//! never stands alone: a name or a word goes with it.

use crate::{Tokens as _, style::text};
use gpui_kit::{App, FontWeight, SharedString, Window, div, prelude::*, px, svg};

fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default()
}

/// The first letter of a person, in the hue of the name. Claude has its voice from the mark of the app.
#[derive(IntoElement)]
pub struct Avatar {
    name: SharedString,
    size: f32,
    claude: bool,
}

impl Avatar {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), size: 18., claude: false }
    }

    pub fn claude() -> Self {
        Self { name: SharedString::default(), size: 18., claude: true }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Avatar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = cx.colors();
        let hue = if self.claude { c.claude } else { c.hues.of(&self.name) };
        let disc = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded_full()
            .bg(c.hues.behind(hue))
            .text_color(hue);
        match self.claude {
            true => disc.child(svg().path("brand/claude_small.svg").size(px(self.size * 0.62)).text_color(hue)),
            false => disc
                .text_size(text((self.size * 0.42).max(9.)))
                .font_weight(FontWeight::SEMIBOLD)
                .line_height(px(self.size))
                .child(initial(&self.name)),
        }
    }
}

/// The first letter of a repository in a small square, in the hue of its name.
#[derive(IntoElement)]
pub struct RepoMark {
    name: SharedString,
    size: f32,
}

impl RepoMark {
    pub fn new(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), size: 16. }
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for RepoMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = cx.colors();
        let hue = c.hues.of(&self.name);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(self.size))
            .rounded(px(4.))
            .bg(c.hues.behind(hue))
            .text_color(hue)
            .text_size(text(self.size * 0.6))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(px(self.size))
            .child(initial(&self.name))
    }
}

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileChange {
    Added,
    Modified,
    Deleted,
    Renamed,
}

/// The letter of a change of a file, in a fixed column so that a list of files keeps its names aligned.
#[derive(IntoElement)]
pub struct ChangeLetter {
    change: FileChange,
}

impl ChangeLetter {
    pub fn new(change: FileChange) -> Self {
        Self { change }
    }
}

impl RenderOnce for ChangeLetter {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = cx.colors();
        let (letter, color) = match self.change {
            FileChange::Added => ("A", c.added),
            FileChange::Modified => ("M", c.hues.amber),
            FileChange::Deleted => ("D", c.removed),
            FileChange::Renamed => ("R", c.hues.blue),
        };
        div()
            .flex_none()
            .w(px(12.))
            .text_size(text(11.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .child(letter)
    }
}
