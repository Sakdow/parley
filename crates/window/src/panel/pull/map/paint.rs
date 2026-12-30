//! The colors of the lines of code in the card.

use super::MapView;
use protocol::{Anchor, DiffSide};
use std::{collections::HashMap, sync::Arc};
use ui::{
    Design,
    code::{self, LineKind, Runs},
    prelude::*,
};

/// A path, a line, and whether the line is of the old code.
pub type CodeLine = (String, u32, bool);

impl MapView {
    pub(super) fn paint_code(&self, lines: Vec<Anchor>, cx: &mut Context<Self>) {
        let theme = Design::global(cx).syntax.clone();
        let work = cx.background_spawn(async move { colors(&lines, &theme) });
        cx.spawn(async move |this, cx| {
            let colors = work.await;
            let _ = this.update(cx, |this, cx| {
                this.colors.extend(colors);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn code_of(&self, anchor: &Anchor) -> ExcerptLine {
        ExcerptLine {
            number: Some(anchor.line),
            kind: if anchor.side == DiffSide::Old { LineKind::Removed } else { LineKind::Added },
            text: anchor.text.clone().into(),
            runs: self.colors.get(&line_of(anchor)).cloned(),
            here: false,
        }
    }
}

fn line_of(anchor: &Anchor) -> CodeLine {
    (anchor.path.clone(), anchor.line, anchor.side == DiffSide::Old)
}

pub fn colors(lines: &[Anchor], theme: &Arc<component::highlighter::HighlightTheme>) -> HashMap<CodeLine, Runs> {
    let mut painter = code::Painter::new(theme.clone());
    let paint = |anchor: &Anchor| {
        let runs = painter.paint(code::language_of(&anchor.path), &anchor.text).into_iter().next()?;
        Some((line_of(anchor), runs))
    };
    lines.iter().filter_map(paint).collect()
}
