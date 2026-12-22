//! The files of a pull request in the tree of their folders. A folder with one folder in it shares its line.

use crate::{
    panel::diff::{File, change_of},
    words,
};
use gpui_kit::accesskit::Role;
use protocol::{FileDiff, FileStatus};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};
use ui::prelude::*;

const INDENT: f32 = 12.;
/// The width of the letter of a file, so the icons of the files and of the folders are in line.
const CHEVRON: f32 = 12.;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: SharedString,
    pub name: SharedString,
    pub icon: FileIcon,
    pub status: FileStatus,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, PartialEq)]
enum Row {
    /// The path of the folder, and the part of it that the line shows.
    Folder {
        path: SharedString,
        name: SharedString,
        icon: FileIcon,
        depth: usize,
    },
    File {
        entry: usize,
        depth: usize,
    },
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
    let entry = |file: &Arc<File>| Entry {
        path: file.path.clone(),
        name: file.path.rsplit('/').next().unwrap_or_default().to_string().into(),
        icon: FileIcon::of(&file.path),
        status: file.status,
        added: file.added,
        removed: file.removed,
    };
    files.iter().map(entry).collect()
}

/// The order of the tree: in each folder, the folders first, then the files, each by name.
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

/// The files of a diff in the order of the tree, so the list and the tree read the same way.
pub fn sorted(mut files: Vec<FileDiff>) -> Vec<FileDiff> {
    files.sort_by(|a, b| tree_order(&a.path, &b.path));
    files
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a str, Folder<'a>>,
    files: Vec<usize>,
}

/// The lines of the tree. The entries come in the order of the tree.
fn rows(entries: &[Entry], closed: &HashSet<SharedString>) -> Vec<Row> {
    let mut root = Folder::default();
    for (index, entry) in entries.iter().enumerate() {
        let mut folder = &mut root;
        let mut parts: Vec<&str> = entry.path.split('/').collect();
        parts.pop();
        for part in parts {
            folder = folder.folders.entry(part).or_default();
        }
        folder.files.push(index);
    }
    let mut rows = Vec::new();
    walk(&root, "", 0, closed, &mut rows);
    rows
}

fn walk(folder: &Folder, path: &str, depth: usize, closed: &HashSet<SharedString>, rows: &mut Vec<Row>) {
    for (name, mut inner) in &folder.folders {
        let mut name = name.to_string();
        while inner.files.is_empty() && inner.folders.len() == 1 {
            let Some((next, below)) = inner.folders.iter().next() else { break };
            name = format!("{name}/{next}");
            inner = below;
        }
        let full = if path.is_empty() { name.clone() } else { format!("{path}/{name}") };
        let full = SharedString::from(full);
        let is_open = !closed.contains(&full);
        // The line can hold several folders. Its icon is the one of the folder with the files.
        let icon = FileIcon::folder(name.rsplit('/').next().unwrap_or(&name), is_open);
        rows.push(Row::Folder { path: full.clone(), name: name.into(), icon, depth });
        if is_open {
            walk(inner, &full, depth + 1, closed, rows);
        }
    }
    rows.extend(folder.files.iter().map(|entry| Row::File { entry: *entry, depth }));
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

    /// Shows which file of the diff is on screen.
    pub fn set_picked(&mut self, path: SharedString, cx: &mut Context<Self>) {
        if self.picked.as_ref() == Some(&path) {
            return;
        }
        self.picked = Some(path);
        if let Some(row) = self.picked_row() {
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
            Row::File { entry, .. } => self.entries.get(*entry).map(|entry| entry.path.clone()),
            Row::Folder { .. } => None,
        }
    }

    fn picked_row(&self) -> Option<usize> {
        self.rows.iter().position(|row| self.path_of(row).is_some() && self.path_of(row) == self.picked)
    }

    fn pick(&mut self, path: SharedString, cx: &mut Context<Self>) {
        self.set_picked(path.clone(), cx);
        cx.emit(Pick(path));
    }

    fn toggle(&mut self, path: SharedString, cx: &mut Context<Self>) {
        if !self.closed.remove(&path) {
            self.closed.insert(path);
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
        let Some(row) = self.rows.get(index).cloned() else { return gpui_kit::Empty.into_any_element() };
        let content = match row {
            Row::Folder { path, name, icon, depth } => self.folder(index, path, name, icon, depth, cx),
            Row::File { entry, depth } => self.file(index, entry, depth, cx),
        };
        div().w_full().px(px(6.)).child(content).into_any_element()
    }

    fn line(&self, index: usize, depth: usize, cx: &App) -> Stateful<Div> {
        let c = *cx.colors();
        div()
            .id(("tree", index))
            .role(Role::TreeItem)
            .row()
            .gap(px(6.))
            .h(px(size::NAV_ROW))
            .pl(px(8. + INDENT * depth as f32))
            .pr(px(8.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
    }

    fn folder(
        &self,
        index: usize,
        path: SharedString,
        name: SharedString,
        glyph: FileIcon,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = *cx.colors();
        let open = !self.closed.contains(&path);
        let chevron = if open { Icon::ChevronDown } else { Icon::ChevronRight };
        self.line(index, depth, cx)
            .aria_label(format!("{name}, {}", if open { "open" } else { "closed" }))
            .text_color(c.text_soft)
            .child(icon(chevron).size(px(CHEVRON)).text_color(c.text_faint))
            .child(file_icon(glyph, false))
            .child(div().fill().truncate().child(name))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(path.clone(), cx)))
            .test_support()
            .into_any_element()
    }

    fn file(&self, index: usize, entry: usize, depth: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(entry) = self.entries.get(entry) else { return gpui_kit::Empty.into_any_element() };
        let c = *cx.colors();
        let on = self.picked.as_ref() == Some(&entry.path);
        let notes = self.notes.get(&entry.path).copied().unwrap_or_default();
        let is_read = self.read.contains(&entry.path);
        let color = match (on, is_read) {
            (true, _) => c.text,
            (false, false) => c.text_soft,
            (false, true) => c.text_faint,
        };
        let path = entry.path.clone();
        self.line(index, depth, cx)
            .aria_label(entry.path.clone())
            .aria_selected(on)
            .when(on, |el| el.bg(c.active))
            .text_color(color)
            .child(ChangeLetter::new(change_of(entry.status)))
            .child(file_icon(entry.icon, false))
            .child(
                div()
                    .fill()
                    .truncate()
                    .when(entry.status == FileStatus::Deleted, |el| el.line_through())
                    .child(entry.name.clone()),
            )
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
            .when(is_read, |el| el.child(icon(Icon::Check).size(px(12.)).flex_none().text_color(c.text_faint)))
            .child(lines(entry.added, entry.removed, cx))
            .tooltip(tip(entry.path.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(path.clone(), cx)))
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
            .role(Role::Tree)
            .aria_label("PR files")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .border_1()
            .border_color(c.line.opacity(0.))
            .focus_visible(move |s| s.border_color(c.link))
            .child(list(self.list.clone(), item).size_full().pt(px(8.)).pb(px(8.)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn entry(path: &str) -> Entry {
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        Entry {
            icon: FileIcon::of(path),
            path: path.to_string().into(),
            name: name.into(),
            status: FileStatus::Modified,
            added: 1,
            removed: 0,
        }
    }

    fn shown(rows: &[Row], entries: &[Entry]) -> Vec<String> {
        let line = |row: &Row| match row {
            Row::Folder { name, depth, .. } => format!("{}{name}/", "  ".repeat(*depth)),
            Row::File { entry, depth } => format!("{}{}", "  ".repeat(*depth), entries[*entry].name),
        };
        rows.iter().map(line).collect()
    }

    #[test]
    fn the_folders_come_before_the_files_and_a_lone_folder_shares_its_line() {
        let mut paths =
            vec!["README.md", "pages/store.py", "crates/window/src/main.rs", "pages/split/a.py", "pages/b.py"];
        paths.sort_by(|a, b| tree_order(a, b));
        let order = ["crates/window/src/main.rs", "pages/split/a.py", "pages/b.py", "pages/store.py", "README.md"];
        assert_eq!(paths, order);
        let entries: Vec<Entry> = paths.iter().map(|path| entry(path)).collect();
        let tree = shown(&rows(&entries, &HashSet::new()), &entries);
        let lines =
            ["crates/window/src/", "  main.rs", "pages/", "  split/", "    a.py", "  b.py", "  store.py", "README.md"];
        assert_eq!(tree, lines);
    }

    #[test]
    fn a_closed_folder_hides_what_it_holds() {
        let entries = [entry("pages/split.py"), entry("pages/store.py"), entry("tests/test_split.py")];
        let closed = HashSet::from([SharedString::from("pages")]);
        assert_eq!(shown(&rows(&entries, &closed), &entries), ["pages/", "tests/", "  test_split.py"]);
    }
}
