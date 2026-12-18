//! The files of a pull request, in the order of the diff.

use crate::{panel::diff::File, words};
use gpui_kit::accesskit::Role;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use ui::prelude::*;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: SharedString,
    /// The name, with its folder if another file has the same one.
    pub name: SharedString,
    /// The folder that the name leaves out.
    pub folder: SharedString,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Row {
    Messages,
    File(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Messages,
    File(SharedString),
}

pub struct FilesView {
    entries: Vec<Entry>,
    /// The number of messages that wait. `None` without a review.
    messages: Option<usize>,
    notes: HashMap<SharedString, usize>,
    read: HashSet<SharedString>,
    picked: Pick,
    rows: Vec<Row>,
    list: ListState,
    focus: FocusHandle,
}

impl EventEmitter<Pick> for FilesView {}

pub fn entries(files: &[Arc<File>]) -> Vec<Entry> {
    let names = names(&files.iter().map(|file| file.path.as_ref()).collect::<Vec<_>>());
    let entry = |(file, name): (&Arc<File>, String)| Entry {
        path: file.path.clone(),
        folder: file.path[..file.path.len() - name.len()].trim_end_matches('/').to_string().into(),
        name: name.into(),
        added: file.added,
        removed: file.removed,
    };
    files.iter().zip(names).map(entry).collect()
}

/// The shortest name of each file that no other file has.
fn names(paths: &[&str]) -> Vec<String> {
    let end = |path: &str, parts: usize| {
        let start = path.rmatch_indices('/').nth(parts - 1).map_or(0, |(at, _)| at + 1);
        path[start..].to_string()
    };
    let mut names: Vec<_> = paths.iter().map(|path| end(path, 1)).collect();
    for parts in 2..=4 {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for name in &names {
            *counts.entry(name.clone()).or_default() += 1;
        }
        for (name, path) in names.iter_mut().zip(paths) {
            if counts.get(name).is_some_and(|count| *count > 1) {
                *name = end(path, parts);
            }
        }
    }
    names
}

fn rows(entries: &[Entry], has_messages: bool) -> Vec<Row> {
    has_messages.then_some(Row::Messages).into_iter().chain((0..entries.len()).map(Row::File)).collect()
}

impl FilesView {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            entries: Vec::new(),
            messages: None,
            notes: HashMap::new(),
            read: HashSet::new(),
            picked: Pick::Messages,
            rows: Vec::new(),
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            focus: cx.focus_handle(),
        })
    }

    pub fn set_entries(&mut self, entries: Vec<Entry>, cx: &mut Context<Self>) {
        self.entries = entries;
        self.refresh(cx);
    }

    pub fn set_marks(
        &mut self,
        messages: Option<usize>,
        notes: HashMap<SharedString, usize>,
        read: HashSet<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if (self.messages, &self.notes, &self.read) != (messages, &notes, &read) {
            (self.messages, self.notes, self.read) = (messages, notes, read);
            self.refresh(cx);
        }
    }

    /// Shows which part of the diff is on screen.
    pub fn set_picked(&mut self, picked: Pick, cx: &mut Context<Self>) {
        if self.picked == picked {
            return;
        }
        self.picked = picked;
        if let Some(row) = self.picked_row() {
            self.list.scroll_to_reveal_item(row);
        }
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let rows = rows(&self.entries, self.messages.is_some());
        if rows != self.rows {
            let same = self.rows.iter().zip(&rows).take_while(|(a, b)| a == b).count();
            self.list.splice(same..self.rows.len(), rows.len() - same);
            self.rows = rows;
        }
        cx.notify();
    }

    fn pick_of(&self, row: Row) -> Option<Pick> {
        match row {
            Row::Messages => Some(Pick::Messages),
            Row::File(index) => self.entries.get(index).map(|entry| Pick::File(entry.path.clone())),
        }
    }

    fn picked_row(&self) -> Option<usize> {
        self.rows.iter().position(|row| self.pick_of(*row).as_ref() == Some(&self.picked))
    }

    fn pick(&mut self, pick: Pick, cx: &mut Context<Self>) {
        self.set_picked(pick.clone(), cx);
        cx.emit(pick);
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let here = self.picked_row();
        let row = match event.keystroke.key.as_str() {
            "down" => self.rows.get(here.map_or(0, |row| row + 1)),
            "up" => here.and_then(|row| row.checked_sub(1)).and_then(|row| self.rows.get(row)),
            "home" => self.rows.first(),
            "end" => self.rows.last(),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(pick) = row.and_then(|row| self.pick_of(*row)) {
            self.pick(pick, cx);
        }
    }

    fn row(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(index).copied() else { return div().into_any_element() };
        div().w_full().px(px(6.)).child(self.content(index, row, cx)).into_any_element()
    }

    fn content(&self, index: usize, row: Row, cx: &mut Context<Self>) -> AnyElement {
        match row {
            Row::Messages => {
                let c = *cx.colors();
                let on = self.picked == Pick::Messages;
                let count = self.messages.unwrap_or_default();
                self.line(index, on, "Messages".into(), cx)
                    .text_color(c.text)
                    .child(icon(Icon::Message).size(px(size::ICON_SMALL)).flex_none())
                    .child(div().fill().truncate().child("Messages"))
                    .child(div().flex_none().type_small().text_color(c.text_faint).child(count.to_string()))
                    .test_support()
                    .into_any_element()
            }
            Row::File(file) => self.file(index, file, cx),
        }
    }

    fn line(&self, index: usize, on: bool, name: SharedString, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = *cx.colors();
        let pick = self.rows.get(index).and_then(|row| self.pick_of(*row));
        div()
            .id(("file", index))
            .role(Role::ListItem)
            .aria_label(name)
            .aria_selected(on)
            .row()
            .gap(px(8.))
            .h(px(size::NAV_ROW))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .when_else(on, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .when_some(pick, |el, pick| {
                el.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(pick.clone(), cx)))
            })
    }

    fn file(&self, index: usize, file: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.entries.get(file) else { return div().into_any_element() };
        let c = *cx.colors();
        let on = self.picked == Pick::File(entry.path.clone());
        let notes = self.notes.get(&entry.path).copied().unwrap_or_default();
        let is_read = self.read.contains(&entry.path);
        let color = match (on || notes > 0, is_read) {
            (true, _) => c.text,
            (false, false) => c.text_soft,
            (false, true) => c.text_faint,
        };
        self.line(index, on, entry.path.clone(), cx)
            .text_color(color)
            .child(
                div()
                    .row()
                    .fill()
                    .gap(px(5.))
                    .child(div().flex_none().max_w_full().truncate().child(entry.name.clone()))
                    .when(!entry.folder.is_empty(), |el| {
                        el.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .type_small()
                                .text_color(c.text_faint)
                                .child(entry.folder.clone()),
                        )
                    }),
            )
            .when(is_read, |el| el.child(icon(Icon::Check).size(px(12.)).flex_none().text_color(c.text_faint)))
            .when(notes > 0, |el| {
                el.child(
                    div()
                        .row()
                        .flex_none()
                        .gap(px(3.))
                        .type_small()
                        .text_color(c.text_faint)
                        .child(icon(Icon::Message).size(px(12.)))
                        .child(notes.to_string()),
                )
            })
            .child(lines(entry.added, entry.removed, cx))
            .tooltip(tip(entry.path.clone()))
            .test_support()
            .into_any_element()
    }
}

/// `+160 −24`
pub fn lines(added: u32, removed: u32, cx: &App) -> Div {
    let c = cx.colors();
    let count = |sign: &str, count: u32| format!("{sign}{}", words::thousands(count.into()));
    div()
        .row()
        .flex_none()
        .gap(px(4.))
        .type_small()
        .when(added > 0 || removed == 0, |el| el.child(div().text_color(c.added).child(count("+", added))))
        .when(removed > 0, |el| el.child(div().text_color(c.removed).child(count("−", removed))))
}

impl Focusable for FilesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.row(index, window, cx));
        div()
            .id("files")
            .test_support()
            .role(Role::List)
            .aria_label("Fichiers de la PR")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .border_1()
            .border_color(c.line.opacity(0.))
            .focus_visible(move |s| s.border_color(c.link))
            .child(list(self.list.clone(), item).size_full().pt(px(7.)).pb(px(8.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn entry(path: &str) -> Entry {
        Entry { path: path.to_string().into(), name: path.to_string().into(), folder: "".into(), added: 1, removed: 0 }
    }

    #[test]
    fn two_files_with_the_same_name_show_their_folder() {
        let paths = ["a/index.ts", "b/index.ts", "c/x/mod.rs", "d/x/mod.rs", "lib.rs"];
        assert_eq!(names(&paths), ["a/index.ts", "b/index.ts", "c/x/mod.rs", "d/x/mod.rs", "lib.rs"]);
        assert_eq!(names(&["src/a.py", "src/b.py"]), ["a.py", "b.py"]);
    }

    #[test]
    fn every_file_shows_in_the_order_of_the_diff() {
        let entries = [entry("a.py"), entry("tests/test_a.py"), entry("README.md")];
        assert_eq!(rows(&entries, true), [Row::Messages, Row::File(0), Row::File(1), Row::File(2)]);
        assert_eq!(rows(&entries, false), [Row::File(0), Row::File(1), Row::File(2)]);
    }
}
