//! The small fields over the text: the new name of a symbol and the line to reach.

use super::{FileView, Way, text};
use crate::{client::Ask as _, panel::code::Wish, words};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Place as CodePlace, Query, Reply};
use std::ops::Range;
use ui::prelude::*;

pub struct Rename {
    pub at: Bounds<Pixels>,
    range: Range<usize>,
    word: String,
    pub field: Entity<InputState>,
    pub note: Option<SharedString>,
    pub busy: bool,
    _events: Subscription,
}

pub struct GoLine {
    pub field: Entity<InputState>,
    /// The cursor and the scroll before, for the user who changes his mind.
    from: usize,
    scroll: Point<Pixels>,
    _events: Subscription,
}

/// `120`, or `120:4` with a column.
fn line_of(text: &str) -> Option<(u32, u32)> {
    let mut parts = text.trim().splitn(2, [':', ',']);
    let line = parts.next()?.trim().parse().ok().filter(|line| *line > 0)?;
    let column = parts.next().and_then(|column| column.trim().parse().ok()).filter(|column| *column > 0);
    Some((line, column.unwrap_or(1)))
}

impl FileView {
    pub fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((range, word)) = self.name(cx) else { return };
        let Some(at) = self.editor.read(cx).range_to_bounds(&range) else { return };
        self.forget(cx);
        let field = cx.new(|cx| {
            let mut field = InputState::new(window, cx);
            field.set_value(word.clone(), window, cx);
            field.set_selected_range(0..word.len(), cx);
            field
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        let events = cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
            InputEvent::PressEnter { .. } => this.send_name(window, cx),
            InputEvent::Blur if this.rename.as_ref().is_some_and(|rename| !rename.busy) => {
                this.rename = None;
                cx.notify();
            }
            _ => {}
        });
        self.rename = Some(Rename { at, range, word, field, note: None, busy: false, _events: events });
        cx.notify();
    }

    /// The engine knows only the text on the disk, so the file is saved first.
    fn send_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = &mut self.rename else { return };
        let name = rename.field.read(cx).value().trim().to_string();
        if name.is_empty() || name == rename.word {
            self.dismiss(window, cx);
            return;
        }
        rename.busy = true;
        rename.note = None;
        self.after_save = Some(Box::new(move |this, window, cx| this.ask_name(name, window, cx)));
        self.save(window, cx);
        cx.notify();
    }

    fn ask_name(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = &self.rename else { return };
        let (start, word) = (rename.range.start, rename.word.clone());
        let editor = self.editor.read(cx);
        let same =
            editor.text().len() >= rename.range.end && editor.text().slice(rename.range.clone()) == word.as_str();
        if !same {
            return self.refuse_name("File changed. Try again.", cx);
        }
        let (line, column) = text::place(editor.text(), start);
        let text = text::line(editor.text(), line as usize - 1);
        let at = CodePlace { repo: self.repo.clone(), path: self.path.clone(), line, column, text };
        let answer = cx.ask(Query::RenameEdits { at, name, text: None });
        self.thinking = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(Reply::Edits(edits)) if edits.is_empty() => this.refuse_name("Can’t rename this.", cx),
                Ok(Reply::Edits(edits)) => {
                    cx.emit(Wish::Edit { repo: this.repo.clone(), edits, old: Some(word) });
                    this.dismiss(window, cx);
                }
                Ok(_) => {}
                Err(refusal) => this.refuse_name(words::refusal_line(&refusal), cx),
            });
        });
    }

    /// The new name waits for an answer that does not come. The field says why, and the user can try again.
    pub fn refuse_name(&mut self, note: impl Into<SharedString>, cx: &mut Context<Self>) {
        if let Some(rename) = self.rename.as_mut().filter(|rename| rename.busy) {
            rename.busy = false;
            rename.note = Some(note.into());
        }
        cx.notify();
    }

    pub fn go_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.way() == Some(Way::Preview) {
            self.show_as(Way::Source, window, cx);
        }
        if !self.shows_text() {
            return cx.propagate();
        }
        self.forget(cx);
        let editor = self.editor.read(cx);
        let (from, scroll) = (editor.cursor(), editor.scroll_offset());
        let (line, column) = self.place(cx);
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(format!("{line}:{column}")));
        field.update(cx, |field, cx| field.focus(window, cx));
        let events = cx.subscribe_in(&field, window, |this, field, event, window, cx| match event {
            InputEvent::Change => {
                if let Some(place) = line_of(&field.read(cx).value()) {
                    this.look_at(place, cx);
                }
            }
            InputEvent::PressEnter { .. } => {
                this.line = None;
                this.editor.update(cx, |editor, cx| editor.focus(window, cx));
                cx.notify();
            }
            InputEvent::Blur => {
                this.line = None;
                cx.notify();
            }
            _ => {}
        });
        self.line = Some(GoLine { field, from, scroll, _events: events });
        cx.notify();
    }

    /// Escape closes what is open here, one thing at a time. False if nothing was.
    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(line) = self.line.take() {
            self.editor.update(cx, |editor, cx| {
                editor.set_selected_range(line.from..line.from, cx);
                editor.set_scroll_offset(line.scroll, cx);
                editor.focus(window, cx);
            });
        } else if self.rename.take().is_some() {
            self.editor.update(cx, |editor, cx| editor.focus(window, cx));
        } else if !self.forget(cx) && self.failure.take().is_none() {
            return false;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_can_have_a_column() {
        assert_eq!(line_of(" 120 "), Some((120, 1)));
        assert_eq!(line_of("120:4"), Some((120, 4)));
        assert_eq!(line_of("120:"), Some((120, 1)));
        assert_eq!((line_of(""), line_of("0"), line_of("abc")), (None, None, None));
    }
}
