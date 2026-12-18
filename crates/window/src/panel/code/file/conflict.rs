//! The file changed on the disk while the user wrote in it. Nothing is lost before he chooses.

use super::{FileView, Saving, State};
use crate::{client::Ask as _, words};
use gpui_kit::component::input::Rope;
use protocol::{Activity, FileText};
use similar::{ChangeTag, TextDiff};
use ui::{
    code::{self, LineKind},
    prelude::*,
};

/// The banner shows where the texts differ. A longer difference is for the diff view.
const MOST: usize = 400;

pub struct Conflict {
    /// `None` if the file is not on the disk any more.
    disk: Option<FileText>,
    rows: Vec<Difference>,
    _compare: Task<()>,
}

#[derive(Debug, Clone, PartialEq)]
enum Difference {
    Gap,
    Line { old: Option<u32>, new: Option<u32>, kind: LineKind, text: SharedString },
}

impl Conflict {
    pub fn gone() -> Self {
        Self { disk: None, rows: Vec::new(), _compare: Task::ready(()) }
    }
}

/// The text of the user is the old side, the text of the disk is the new one.
fn compare(mine: &str, disk: &str) -> Vec<Difference> {
    let diff = TextDiff::from_lines(mine, disk);
    let mut rows = Vec::new();
    for group in diff.grouped_ops(1) {
        if !rows.is_empty() {
            rows.push(Difference::Gap);
        }
        for change in group.iter().flat_map(|op| diff.iter_changes(op)) {
            let number = |index: Option<usize>| index.map(|index| index as u32 + 1);
            rows.push(Difference::Line {
                old: number(change.old_index()),
                new: number(change.new_index()),
                kind: match change.tag() {
                    ChangeTag::Equal => LineKind::Same,
                    ChangeTag::Insert => LineKind::Added,
                    ChangeTag::Delete => LineKind::Removed,
                },
                text: change.value().trim_end_matches(['\r', '\n']).to_string().into(),
            });
            if rows.len() == MOST {
                return rows;
            }
        }
    }
    rows
}

impl FileView {
    pub(super) fn oppose(&mut self, disk: FileText, cx: &mut Context<Self>) {
        let mine = self.editor.read(cx).text().clone();
        let theirs = disk.text.clone();
        let rows = cx.background_spawn(async move { compare(&mine.to_string(), &theirs) });
        let compare = cx.spawn(async move |this, cx| {
            let rows = rows.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(conflict) = &mut this.conflict {
                    conflict.rows = rows;
                    cx.notify();
                }
            });
        });
        self.give_up(None);
        self.rename = None;
        self.conflict = Some(Conflict { disk: Some(disk), rows: Vec::new(), _compare: compare });
        cx.emit(super::Changed);
        cx.notify();
    }

    /// Takes the text of the disk. The user can undo it.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conflict) = self.conflict.take() else { return };
        match conflict.disk {
            Some(file) => {
                let disk = Rope::from(file.text.as_str());
                self.settle(disk.clone(), file.hash.clone());
                self.patch(&disk, window, cx);
                self.draw_strip(&file.changed, cx);
                self.find_tests(cx);
                self.underline(cx);
                self.editor.update(cx, |editor, cx| editor.focus(window, cx));
            }
            None => {
                self.dirty = false;
                self.state = State::Missing;
            }
        }
        cx.emit(super::Changed);
        cx.notify();
    }

    /// Writes the text of the user over the one that the banner shows. An empty hash makes the file again.
    fn overwrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conflict) = self.conflict.take() else { return };
        let base = conflict.disk.map(|file| file.hash).unwrap_or_default();
        self.write(base, window, cx);
        self.editor.update(cx, |editor, cx| editor.focus(window, cx));
        cx.emit(super::Changed);
    }

    pub fn is_stuck(&self) -> bool {
        self.conflict.is_some() || self.saving != Saving::No
    }

    fn is_claude_here(&self, cx: &App) -> bool {
        let thread = self.scope.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread));
        thread.is_some_and(|thread| matches!(thread.activity, Activity::Editing { .. } | Activity::Running { .. }))
    }

    pub(super) fn banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let conflict = self.conflict.as_ref()?;
        let c = *cx.colors();
        let name = words::file_name(&self.path);
        let (text, keep, leave) = match &conflict.disk {
            Some(_) if self.is_claude_here(cx) => {
                (format!("Claude a changé {name} pendant que tu écrivais"), "Écraser", "Recharger")
            }
            Some(_) => (format!("{name} a changé sur le disque pendant que tu écrivais"), "Écraser", "Recharger"),
            None => (format!("{name} n’est plus sur le disque"), "L’enregistrer à nouveau", "Abandonner mon texte"),
        };
        let reload = cx.listener(|this, _: &ClickEvent, window, cx| this.reload(window, cx));
        let overwrite = cx.listener(|this, _: &ClickEvent, window, cx| this.overwrite(window, cx));
        let head = div()
            .row()
            .flex_wrap()
            .gap(px(8.))
            .pl(px(12.))
            .pr(px(8.))
            .py(px(6.))
            .child(Dot::new(Tone::Signal))
            .child(div().flex_1().min_w(px(160.)).child(text))
            .child(Button::new("reload", leave).small().on_click(reload))
            .child(Button::new("overwrite", keep).small().on_click(overwrite));
        let line = |(index, row): (usize, &Difference)| match row {
            Difference::Gap => div().h(px(9.)).border_b_1().border_color(c.line).mb(px(8.)).into_any_element(),
            Difference::Line { old, new, kind, text } => {
                let line = code::Line {
                    old: *old,
                    new: *new,
                    kind: *kind,
                    text: text.clone(),
                    runs: None,
                    both: true,
                    lit: false,
                };
                code::wrapped(index, line, cx).into_any_element()
            }
        };
        let rows: Vec<_> = conflict.rows.iter().enumerate().map(line).collect();
        let legend = div().px(px(12.)).pb(px(6.)).type_small().text_color(c.text_faint);
        let legend = legend.child("En vert le texte du disque. En rouge le tien.");
        let diff = div().id("conflict-diff").max_h(px(200.)).overflow_y_scroll().border_t_1().border_color(c.line);
        let has_rows = !rows.is_empty();
        let banner = div().id("conflict").test_support().role(accesskit::Role::Alert).aria_label("Conflit");
        let banner = banner.col().flex_none().border_b_1().border_color(c.line_strong).bg(c.raised).child(head);
        let banner = banner.when(has_rows, |el| el.child(legend).child(diff.children(rows)));
        Some(banner.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_of_the_user_is_the_old_side() {
        let rows = compare("a\nmine\nb\nc\nd\ne\nf\n", "a\ntheirs\nb\nc\nd\ne\ng\n");
        let kinds: Vec<_> = rows
            .iter()
            .map(|row| match row {
                Difference::Gap => "~".to_string(),
                Difference::Line { kind: LineKind::Same, text, .. } => format!(" {text}"),
                Difference::Line { kind: LineKind::Added, text, .. } => format!("+{text}"),
                Difference::Line { kind: LineKind::Removed, text, .. } => format!("-{text}"),
            })
            .collect();
        assert_eq!(kinds, [" a", "-mine", "+theirs", " b", "~", " e", "-f", "+g"]);
    }

    #[test]
    fn a_very_long_difference_is_cut() {
        assert_eq!(compare(&"a\n".repeat(1_000), &"b\n".repeat(1_000)).len(), MOST);
    }
}
