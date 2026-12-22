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

use crate::{Design, style};
use gpui_kit::{
    AbsoluteLength, App, ElementId, Entity, HighlightStyle, Overflow, Pixels, SharedString, StyleRefinement,
    component::text::{MarkdownExtensions, TextView, TextViewState, TextViewStyle},
    prelude::*,
    px, rems, transparent_black,
};
use std::{borrow::Cow, sync::LazyLock};
use web_image::WebImage;

/// The size of the titles, from the first level.
#[derive(Clone, Copy)]
enum Titles {
    /// For a text that fills a column.
    Page,
    /// For a short text in a card.
    Card,
}

impl Titles {
    fn size(self, level: u8) -> Pixels {
        let size = match (self, level) {
            (Self::Page, 1) => 24.,
            (Self::Page, 2) => 19.,
            (Self::Page, 3) => 16.,
            (Self::Page, 4) => 15.,
            (Self::Card, 1) => 17.,
            (Self::Card, 2) => 15.,
            (Self::Card, 3) => 14.,
            _ => 13.,
        };
        style::text(size)
    }
}

/// A text that Claude writes. The state stays in the view, so a scroll does not parse the text again.
pub fn prose(state: &Entity<TextViewState>, cx: &App) -> TextView {
    dressed(TextView::new(state), Titles::Page, cx)
}

/// A short text in Markdown.
pub fn markdown(id: impl Into<ElementId>, text: impl Into<SharedString>, cx: &App) -> TextView {
    let text = text.into();
    let text = match source::folded(&text) {
        Cow::Borrowed(_) => text,
        Cow::Owned(text) => text.into(),
    };
    dressed(TextView::markdown(id, text), Titles::Card, cx)
}

fn dressed(text: TextView, titles: Titles, cx: &App) -> TextView {
    let c = cx.global::<Design>().palette;
    // The toolkit parses the text again when the parsers change, so all the texts share one set.
    static BLOCKS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
        fold::install(notes::install(diagram::install(MarkdownExtensions::default()))).plugin(WebImage)
    });
    let place = place::here(cx);
    let images = place.clone();
    text.style(text_style(titles, cx))
        .inline_code_style(
            StyleRefinement::default().bg(c.raised).text_color(c.text).rounded(px(4.)).px(px(4.)).py(px(1.)),
        )
        .selectable(true)
        .markdown_extensions(BLOCKS.clone())
        .code_block_actions(code::head)
        .image_source(move |url| place::image(images.as_ref(), url))
        .on_link_click(place::on_click(place))
}

fn text_style(titles: Titles, cx: &App) -> TextViewStyle {
    let design = Design::global(cx);
    let c = design.palette;
    let mut table = StyleRefinement::default().bg(transparent_black()).border_0();
    table.overflow.x = Some(Overflow::Scroll);
    let mut cell = StyleRefinement::default().border_color(transparent_black()).py(px(6.)).pl_0().pr(px(20.));
    cell.text.line_height = Some(AbsoluteLength::from(px(20.)).into());
    let mut style = TextViewStyle::default()
        .paragraph_gap(rems(0.75))
        .heading_font_size(move |level, _: Pixels| titles.size(level))
        .code_block(code::block(&c))
        .table(table)
        .table_head(
            StyleRefinement::default().bg(transparent_black()).text_color(c.text_faint).border_color(c.line_strong),
        )
        .table_cell(cell)
        .inline_code(HighlightStyle { background_color: Some(c.raised), ..Default::default() });
    // The style names no theme of colors: with one, the toolkit compiles each grammar in a frame. See `code::block`.
    style.is_dark = design.look.dark;
    style
}
