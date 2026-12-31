//! A text in Markdown, with one style in the whole app: a message, a plan, a pull request, a file.

mod code;
pub(crate) mod diagram;
mod document;
mod fold;
mod link;
mod notes;
mod place;
mod source;
mod viewer;
mod web_image;

pub use diagram::{ExpandDiagram, is_diagram};
pub use document::Document;
pub use link::OpenPath;
pub use place::Folder;
pub use viewer::DiagramView;

use crate::{Design, Palette, style};
use gpui_kit::{
    AbsoluteLength, App, ElementId, Entity, FontWeight, HighlightStyle, Hsla, Overflow, SharedString, StyleRefinement,
    base::{TextView, TextViewStyle},
    component::text::{MarkdownExtensions, TextViewState},
    prelude::*,
    px, rems, transparent_black,
};
use std::{borrow::Cow, sync::LazyLock};
use web_image::WebImage;

/// The size of the text around the titles.
#[derive(Clone, Copy)]
enum Body {
    /// A file, a ticket, a card: 14 px.
    Page,
    /// What people and Claude say: 15 px.
    Message,
}

impl Body {
    /// The size and the height of a line of a title, from the first level.
    fn title(self, level: u8) -> (f32, f32) {
        match (self, level) {
            (_, 1) => (18., 26.),
            (Self::Page, 2) => (15., 23.),
            (Self::Page, _) => (14., 22.),
            (Self::Message, 2) => (16., 24.),
            (Self::Message, _) => (15., 24.),
        }
    }
}

/// A text that Claude writes. The state stays in the view, so a scroll does not parse the text again. `text` is the text
/// of the state.
pub fn prose(state: &Entity<TextViewState>, text: &str, cx: &App) -> TextView {
    dressed(TextView::new(state), Body::Message, Design::global(cx).palette.text, has_wide_table(text), cx)
}

/// A table with more columns than a page can show. The columns of the others share the width, so all of them show.
fn has_wide_table(text: &str) -> bool {
    const MOST: usize = 9;
    text.lines().any(|line| line.trim_start().starts_with('|') && line.matches('|').count() > MOST + 1)
}

/// A short text in Markdown.
pub fn markdown(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> TextView {
    folded(id, text, Body::Page, Design::global(cx).palette.text, cx)
}

/// A short text in Markdown that steps back behind the others.
pub fn markdown_soft(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> TextView {
    folded(id, text, Body::Page, Design::global(cx).palette.text_soft, cx)
}

/// What a person wrote, in the size of a message.
pub fn markdown_message(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> TextView {
    folded(id, text, Body::Message, Design::global(cx).palette.text, cx)
}

fn folded(id: impl Into<ElementId>, text: impl Into<SharedString>, body: Body, ink: Hsla, cx: &App) -> TextView {
    let text = text.into();
    let text = match source::folded(&text) {
        Cow::Borrowed(_) => text,
        Cow::Owned(text) => text.into(),
    };
    let wide = has_wide_table(&text);
    dressed(TextView::markdown(id, text), body, ink, wide, cx)
}

fn dressed(text: TextView, body: Body, ink: Hsla, wide: bool, cx: &App) -> TextView {
    // The toolkit parses the text again when the parsers change, so all the texts share one set.
    static BLOCKS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
        fold::install(notes::install(diagram::install(MarkdownExtensions::default()))).plugin(WebImage)
    });
    let place = place::here(cx);
    let images = place.clone();
    text.style(text_style(body, ink, wide, Design::global(cx)))
        .selectable(true)
        .markdown_extensions(BLOCKS.clone())
        .code_block_actions(code::corner)
        .image_source(move |url| place::image(images.as_ref(), url))
        .on_link_click(place::on_click(place))
}

fn text_style(body: Body, ink: Hsla, wide: bool, design: &Design) -> TextViewStyle {
    let c = design.palette;
    let mut table = StyleRefinement::default().bg(transparent_black()).border_0();
    // A table that scrolls gives a wide floor to each column, so its last ones start out of the page.
    table.overflow.x = wide.then_some(Overflow::Scroll);
    let mut cell = StyleRefinement::default().border_color(transparent_black()).py(px(6.)).pl_0().pr(px(20.));
    cell.text.line_height = Some(AbsoluteLength::from(px(20.)).into());
    TextViewStyle::default()
        .with_foreground(ink)
        .with_muted_foreground(c.text_soft)
        .with_link(ink)
        .with_link_hover(c.text_strong)
        .with_selection(c.selection)
        .with_border(c.line_strong)
        .with_paragraph_gap(rems(0.75))
        .with_heading(move |level| title(body, level, &c))
        .with_list_style(StyleRefinement::default().text_left().min_w(px(18.)).pr(px(4.)).text_color(c.text_faint))
        .with_code_background(c.window)
        .with_code_block(code::block(&c))
        .with_table(table)
        .with_table_head(
            StyleRefinement::default().bg(transparent_black()).text_color(c.text_soft).border_color(c.line_strong),
        )
        .with_table_cell(cell)
        .with_table_row_hover(c.raised)
        .with_inline_code(HighlightStyle { background_color: Some(c.hover), ..Default::default() })
        .with_inline_code_style(
            StyleRefinement::default()
                .bg(c.hover)
                .text_color(ink)
                .text_size(style::text(12.5))
                .rounded(px(4.))
                .px(px(5.))
                .py(px(1.)),
        )
        .with_dark(design.look.dark)
}

fn title(body: Body, level: u8, c: &Palette) -> StyleRefinement {
    let (size, line) = body.title(level);
    StyleRefinement::default()
        .text_size(style::text(size))
        .line_height(px(line))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c.text_strong)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_table_with_many_columns_scrolls() {
        let row = |columns: usize| format!("Text\n\n|{}", " a |".repeat(columns));
        assert!(!has_wide_table(&row(9)));
        assert!(has_wide_table(&row(10)));
        assert!(!has_wide_table("a | b | c | d | e | f | g | h | i | j | k | l"), "this line is not a row");
    }
}
