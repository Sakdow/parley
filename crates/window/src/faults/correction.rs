//! The correction that Claude proposes and its lines.

use super::{
    FaultsPage,
    detail::source,
    facts::{self, DiffFile, DiffLine},
};
use gpui_kit::component::highlighter::HighlightTheme;
use protocol::Cure;
use std::rc::Rc;
use ui::{
    code::{self, LineKind, Runs},
    prelude::*,
};

/// A longer correction scrolls in its own box.
const LINES: usize = 24;

pub struct Drawn {
    pub line: DiffLine,
    pub runs: Option<Runs>,
}

/// The colors of each line of each file. The removed lines and the added lines are two texts, so one
/// does not break the colors of the other.
pub fn colors(files: &[DiffFile], theme: &HighlightTheme) -> Vec<Vec<Runs>> {
    let color = |file: &DiffFile| {
        let language = code::language_of(&file.path);
        let side = |skipped: LineKind| {
            let shown = |line: &DiffLine| if line.kind == skipped { String::new() } else { line.text.to_string() };
            let text = file.lines.iter().map(shown).collect::<Vec<_>>().join("\n");
            code::highlight(language, &text, theme)
        };
        let (old, new) = (side(LineKind::Added), side(LineKind::Removed));
        let pick = |(at, line): (usize, &DiffLine)| {
            let from = if line.kind == LineKind::Removed { &old } else { &new };
            from.get(at).cloned().unwrap_or_default()
        };
        file.lines.iter().enumerate().map(pick).collect()
    };
    files.iter().map(color).collect()
}

impl FaultsPage {
    /// What changes, how sure Claude is, and the test that keeps the error away.
    pub(super) fn cure(&self, cure: &Cure, cx: &App) -> Div {
        let sizes = self.open.iter().flat_map(|open| &open.files);
        let (added, removed) = sizes.fold((0, 0), |(a, r), file| (a + file.added, r + file.removed));
        let change = markdown("change", cure.change.trim().to_string(), cx);
        let (sure, why) = facts::sure(cure.sure);
        let test = Some(cure.test.trim()).filter(|test| !test.is_empty());
        fault_part("Fix of Claude", cx)
            .child(fault_line(change, Some(line_counts(added, removed, cx).into_any_element())))
            .child(fault_note(format!("{sure}. {why}"), cx))
            .children(test.map(|test| fault_note(format!("Adds the test {test}."), cx)))
    }

    /// The files of the correction, under the buttons that answer it.
    pub(super) fn files(&self, cx: &mut Context<Self>) -> Option<Div> {
        let open = self.open.as_ref().filter(|open| !open.files.is_empty())?;
        let repo = self.repo(cx);
        let file = |(at, (file, lines)): (usize, (&DiffFile, &Rc<[Drawn]>))| {
            let first = file.lines.iter().find(|line| line.kind != LineKind::Same);
            let first = first.and_then(|line| line.new.or(line.old));
            let show = repo.as_ref().map(|repo| source(repo, &file.path, first));
            fault_file(at, &file.path, (file.added, file.removed), show, rows(at, lines), cx)
        };
        let files: Vec<_> = open.files.iter().zip(&open.drawn).enumerate().map(file).collect();
        Some(fault_part("Changed files", cx).children(files))
    }
}

fn rows(at: usize, lines: &Rc<[Drawn]>) -> impl IntoElement + use<> {
    let height = lines.len().min(LINES) as f32 * size::CODE_LINE;
    let lines = lines.clone();
    uniform_list(("diff", at), lines.len(), move |range, _, cx| {
        let line = |index: usize| {
            let Drawn { line, runs } = &lines[index];
            let drawn = code::Line {
                old: line.old,
                new: line.new,
                kind: line.kind,
                text: line.text.clone(),
                runs: runs.clone(),
                both: true,
                lit: false,
            };
            let edge = cx.colors().line_strong;
            code::line(index, drawn, cx).when(line.jumps, |el| el.border_t_1().border_color(edge))
        };
        range.map(line).collect::<Vec<_>>()
    })
    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
    .h(px(height))
    .w_full()
}
