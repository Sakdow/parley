//! The notes of GitHub: a quote that opens with `[!NOTE]` and its four companions.

use crate::{Icon, Layout as _, Palette, Tokens as _, Type as _, parts::icon, size};
use gpui_kit::{Hsla, component::text::MarkdownExtensions, div, prelude::*, px};

type Hue = fn(&Palette) -> Hsla;

const NOTES: [(&str, &str, Icon, Hue); 5] = [
    ("note", "Note", Icon::Message, |c| c.link),
    ("tip", "Tip", Icon::Skill, |c| c.added),
    ("important", "Important", Icon::Goal, |c| c.hues.violet),
    ("warning", "Warning", Icon::Warning, |c| c.hues.amber),
    ("caution", "Caution", Icon::Stop, |c| c.removed),
];

pub fn install(blocks: MarkdownExtensions) -> MarkdownExtensions {
    NOTES.into_iter().fold(blocks, |blocks, (name, title, glyph, hue)| {
        blocks.block_surface(name, move |_, cx| {
            let hue = hue(cx.colors());
            div().border_l_2().border_color(hue).pl(px(14.)).py(px(2.)).child(
                div()
                    .row()
                    .gap(px(7.))
                    .h(px(24.))
                    .type_small()
                    .strong()
                    .text_color(hue)
                    .child(icon(glyph).size(px(size::ICON_SMALL)))
                    .child(title),
            )
        })
    })
}
