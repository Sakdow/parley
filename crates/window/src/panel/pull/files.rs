//! The files of a pull request, folder by folder. The diff follows the file that the user picks here.

use crate::panel::diff::{File, change_of};
use gpui_kit::accesskit::Role;
use protocol::{FileDiff, FileStatus};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    sync::Arc,
};
use ui::prelude::*;

/// The folders at the end of a path that tell where a file is.
const SHOWN: usize = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: SharedString,
    pub status: FileStatus,
}

#[derive(Debug, Clone, PartialEq)]
enum Row {
    Folder(SharedString),
    /// The index of an entry.
    File(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pick(pub SharedString);

pub struct FilesView {
    entries: Vec<Entry>,
    notes: HashMap<SharedString, usize>,
    read: HashSet<SharedString>,
    closed: HashSet<SharedString>,
    picked: Option<SharedString>,
    rows: Vec<Row>,
    list: ListState,
    focus: FocusHandle,
}

impl EventEmitter<Pick> for FilesView {}

pub fn entries(files: &[Arc<File>]) -> Vec<Entry> {
    files.iter().map(|file| Entry { path: file.path.clone(), status: file.status }).collect()
}

/// In each folder, the folders first, then the files, each by name.
pub fn tree_order(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('/').peekable(), b.split('/').peekable());
    loop {
        match (a.next(), b.next()) {
            (Some(x), Some(y)) => {
                let (x_dir, y_dir) = (a.peek().is_some(), b.peek().is_some());
                let order = y_dir.cmp(&x_dir).then_with(|| x.cmp(y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (x, y) => return x.is_some().cmp(&y.is_some()),
        }
    }
}

/// The files of a diff in the order of the tree, so F7 goes down the list.
pub fn sorted(mut files: Vec<FileDiff>) -> Vec<FileDiff> {
    files.sort_by(|a, b| tree_order(&a.path, &b.path));
    files
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The end of the path of a folder.
fn name_of(folder: &str) -> String {
    if folder.is_empty() {
        return "At the root".into();
    }
    let parts: Vec<&str> = folder.split('/').collect();
    parts[parts.len().saturating_sub(SHOWN)..].join("/")
}

/// Each folder with files, then its files. The entries come in the order of the tree.
fn rows(entries: &[Entry], closed: &HashSet<SharedString>) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut last: Option<&str> = None;
    for (index, entry) in entries.iter().enumerate() {
        let folder = folder_of(&entry.path);
        if last != Some(folder) {
            rows.push(Row::Folder(folder.to_string().into()));
            last = Some(folder);
        }
        if !closed.contains(folder) {
            rows.push(Row::File(index));
        }
    }
    rows
}

impl FilesView {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            entries: Vec::new(),
            notes: HashMap::new(),
            read: HashSet::new(),
            closed: HashSet::new(),
            picked: None,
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
        notes: HashMap<SharedString, usize>,
        read: HashSet<SharedString>,
        cx: &mut Context<Self>,
    ) {
        if (&self.notes, &self.read) != (&notes, &read) {
            (self.notes, self.read) = (notes, read);
            cx.notify();
        }
    }

    /// Shows which file is on the screen. Its folder opens.
    pub fn set_picked(&mut self, path: SharedString, cx: &mut Context<Self>) {
        if self.picked.as_ref() == Some(&path) {
            return;
        }
        if self.closed.remove(folder_of(&path)) {
            self.refresh(cx);
        }
        self.picked = Some(path);
        let is_picked = |row: &Row| self.path_of(row).is_some() && self.path_of(row) == self.picked;
        if let Some(row) = self.rows.iter().position(is_picked) {
            self.list.scroll_to_reveal_item(row);
        }
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let rows = rows(&self.entries, &self.closed);
        if rows != self.rows {
            let same = self.rows.iter().zip(&rows).take_while(|(a, b)| a == b).count();
            self.list.splice(same..self.rows.len(), rows.len() - same);
            self.rows = rows;
        }
        cx.notify();
    }

    fn path_of(&self, row: &Row) -> Option<SharedString> {
        match row {
            Row::File(entry) => self.entries.get(*entry).map(|entry| entry.path.clone()),
            Row::Folder(_) => None,
        }
    }

    fn pick(&mut self, path: SharedString, cx: &mut Context<Self>) {
        self.set_picked(path.clone(), cx);
        cx.emit(Pick(path));
    }

    fn toggle(&mut self, folder: SharedString, cx: &mut Context<Self>) {
        if !self.closed.remove(&folder) {
            self.closed.insert(folder);
        }
        self.refresh(cx);
    }

    /// The keyboard goes from file to file. A click opens or closes a folder.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let files: Vec<SharedString> = self.rows.iter().filter_map(|row| self.path_of(row)).collect();
        let here = self.picked.as_ref().and_then(|picked| files.iter().position(|path| path == picked));
        let path = match event.keystroke.key.as_str() {
            "down" => files.get(here.map_or(0, |at| at + 1)),
            "up" => here.and_then(|at| at.checked_sub(1)).and_then(|at| files.get(at)),
            "home" => files.first(),
            "end" => files.last(),
            _ => return,
        };
        cx.stop_propagation();
        if let Some(path) = path.cloned() {
            self.pick(path, cx);
        }
    }

    fn row(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.rows.get(index).cloned() {
            Some(Row::Folder(folder)) => {
                let open = !self.closed.contains(&folder);
                let name = name_of(&folder);
                let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(folder.clone(), cx));
                tree_folder(("tree", index), name, open, toggle, cx).into_any_element()
            }
            Some(Row::File(entry)) => {
                let Some(entry) = self.entries.get(entry) else { return gpui_kit::Empty.into_any_element() };
                let file = TreeFile {
                    change: change_of(entry.status),
                    notes: self.notes.get(&entry.path).copied().unwrap_or_default(),
                    is_read: self.read.contains(&entry.path),
                    is_open: self.picked.as_ref() == Some(&entry.path),
                    path: entry.path.clone(),
                };
                let path = entry.path.clone();
                let pick = cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(path.clone(), cx));
                file.draw(("tree", index), pick, cx).into_any_element()
            }
            None => gpui_kit::Empty.into_any_element(),
        }
    }
}

impl Focusable for FilesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.row(index, window, cx));
        let read = self.entries.iter().filter(|entry| self.read.contains(&entry.path)).count();
        let head = tree_head(format!("{read} of {} viewed", self.entries.len()), cx);
        div()
            .id("files")
            .test_support()
            .role(Role::Tree)
            .aria_label("PR files")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(Self::key_down))
            .col()
            .size_full()
            .child(head)
            .child(list(self.list.clone(), item).fill().min_h_0().pb(px(20.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn entry(path: &str) -> Entry {
        Entry { path: path.to_string().into(), status: FileStatus::Modified }
    }

    fn shown(rows: &[Row], entries: &[Entry]) -> Vec<String> {
        let line = |row: &Row| match row {
            Row::Folder(folder) => format!("{}/", name_of(folder)),
            Row::File(entry) => entries[*entry].path.rsplit('/').next().unwrap_or_default().to_string(),
        };
        rows.iter().map(line).collect()
    }

    #[test]
    fn each_folder_comes_one_time_with_its_files() {
        let mut paths =
            vec!["README.md", "pages/store.py", "crates/window/src/main.rs", "pages/split/a.py", "pages/b.py"];
        paths.sort_by(|a, b| tree_order(a, b));
        let order = ["crates/window/src/main.rs", "pages/split/a.py", "pages/b.py", "pages/store.py", "README.md"];
        assert_eq!(paths, order);
        let entries: Vec<Entry> = paths.iter().map(|path| entry(path)).collect();
        let lines = [
            "window/src/",
            "main.rs",
            "pages/split/",
            "a.py",
            "pages/",
            "b.py",
            "store.py",
            "At the root/",
            "README.md",
        ];
        assert_eq!(shown(&rows(&entries, &HashSet::new()), &entries), lines);
    }

    #[test]
    fn a_closed_folder_hides_its_files() {
        let entries = [entry("pages/split.py"), entry("pages/store.py"), entry("tests/test_split.py")];
        let closed = HashSet::from([SharedString::from("pages")]);
        assert_eq!(shown(&rows(&entries, &closed), &entries), ["pages/", "tests/", "test_split.py"]);
    }
}
