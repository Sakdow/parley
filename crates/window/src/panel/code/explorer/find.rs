//! What the field finds: the names of the files, the functions and the types, then the lines that have the text, one
//! group for each file.

use super::{Explorer, Kind, Stop, Wish};
use crate::{client::Ask as _, panel::code::tree::Key};
use protocol::{FileStatus, FoundFile, Grep, Place, Query, Reply, RepoId, Symbol};
use std::collections::HashSet;
use ui::prelude::*;

/// A shorter text is on too many lines.
const SHORTEST: usize = 3;
/// What each group shows. The rest of a file comes with a click.
const FILES: usize = 12;
const NAMES: u32 = 8;
const GROUPS: usize = 12;
const LINES: usize = 5;
const MOST: u32 = 400;

/// A row of the results.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hit {
    Title(SharedString, Option<usize>),
    /// By its place in the files.
    File(usize),
    /// By its place in the names.
    Name(usize),
    /// By its place in the lines.
    Line(usize),
    /// The lines of a file that do not show.
    More(Key, usize),
}

#[derive(Default)]
pub(super) struct Found {
    pub text: String,
    pub files: Vec<(FoundFile, FileIcon)>,
    pub names: Vec<(Symbol, FileIcon)>,
    /// The folder of the names.
    pub of: Option<RepoId>,
    pub lines: Vec<Place>,
    pub rows: Vec<Hit>,
    /// The line at the end of the text, such as `client.ts:12`.
    at: Option<u32>,
    /// The files that show all their lines.
    whole: HashSet<Key>,
    /// The search of the names and of the lines did not end.
    pub waits: bool,
}

impl Found {
    /// `groups` is false beside a thread, where the list has only the files.
    fn arrange(&mut self, groups: bool) {
        self.rows.clear();
        if !groups {
            self.rows.extend((0..self.files.len()).map(Hit::File));
            return;
        }
        if !self.files.is_empty() {
            self.rows.push(Hit::Title("Files".into(), None));
            self.rows.extend((0..self.files.len().min(FILES)).map(Hit::File));
        }
        if !self.names.is_empty() {
            self.rows.push(Hit::Title("Names".into(), None));
            self.rows.extend((0..self.names.len()).map(Hit::Name));
        }
        let mut of_files: Vec<(Key, Vec<usize>)> = Vec::new();
        for (index, line) in self.lines.iter().enumerate() {
            match of_files.iter_mut().find(|((repo, path), _)| *repo == line.repo && *path == line.path) {
                Some((_, lines)) => lines.push(index),
                None => of_files.push(((line.repo.clone(), line.path.clone()), vec![index])),
            }
        }
        of_files.sort_by_key(|(_, lines)| std::cmp::Reverse(lines.len()));
        for (key, lines) in of_files.into_iter().take(GROUPS) {
            let name = key.1.rsplit('/').next().unwrap_or_default().to_string();
            self.rows.push(Hit::Title(name.into(), Some(lines.len())));
            let shown = if self.whole.contains(&key) { lines.len() } else { lines.len().min(LINES) };
            self.rows.extend(lines.iter().take(shown).copied().map(Hit::Line));
            if shown < lines.len() {
                self.rows.push(Hit::More(key, lines.len() - shown));
            }
        }
    }

    fn stop(&self, hit: &Hit) -> Option<Stop> {
        Some(match hit {
            Hit::Title(..) => return None,
            Hit::File(index) => {
                let (file, _) = self.files.get(*index)?;
                Stop::Found((file.repo.clone(), file.path.clone()))
            }
            Hit::Name(index) => {
                let (name, _) = self.names.get(*index)?;
                Stop::Name((self.of.clone()?, name.path.clone()), name.line)
            }
            Hit::Line(index) => {
                let line = self.lines.get(*index)?;
                Stop::Line((line.repo.clone(), line.path.clone()), line.line, line.column)
            }
            Hit::More(key, _) => Stop::More(key.clone()),
        })
    }

    pub fn stops(&self) -> Vec<Stop> {
        self.rows.iter().filter_map(|hit| self.stop(hit)).collect()
    }

    /// The row of a stop.
    pub fn row_of(&self, stop: &Stop) -> Option<usize> {
        self.rows.iter().position(|hit| self.stop(hit).as_ref() == Some(stop))
    }
}

/// `client.ts:12` is a file and a line.
fn place_in(text: &str) -> (&str, Option<u32>) {
    let place = text.rsplit_once(':').and_then(|(name, line)| Some((name, line.parse().ok()?)));
    place.map_or((text, None), |(name, line)| (name, Some(line)))
}

impl Explorer {
    pub fn is_finding(&self, cx: &App) -> bool {
        !self.filter.read(cx).value().trim().is_empty()
    }

    pub fn focus_field(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.update(cx, |filter, cx| {
            filter.focus(window, cx);
            let end = filter.text().len();
            filter.set_selected_range(0..end, cx);
        });
    }

    pub(super) fn search(&mut self, cx: &mut Context<Self>) {
        let text = self.filter.read(cx).value().trim().to_string();
        let (false, Some(workspace)) = (text.is_empty(), self.workspace(cx)) else {
            self.asking = Task::ready(());
            self.found = None;
            return cx.notify();
        };
        let groups = self.scope.is_page();
        let (name, at) = place_in(&text);
        let files = cx.ask(Query::FindFile { workspace, text: name.to_string() });
        let copy = self.scope.copy.clone().filter(|_| at.is_none() && text.chars().count() >= SHORTEST);
        let more = copy.clone().map(|copy| {
            let names = Query::Names { repo: copy.clone(), text: text.clone(), limit: NAMES };
            let lines = Grep {
                repos: vec![copy],
                pattern: text.clone(),
                regex: false,
                case: false,
                word: false,
                globs: Vec::new(),
                limit: MOST,
            };
            (names, Query::Grep(lines))
        });
        let name = name.to_lowercase();
        self.asking = cx.spawn(async move |this, cx| {
            let Ok(Reply::Files(files)) = files.await else { return };
            let waits = more.is_some();
            let shown = this.update(cx, |this, cx| {
                let files = this.known_files(files, &name, cx);
                let mut found = Found { text, files, of: copy, at, waits, ..Found::default() };
                found.arrange(groups);
                this.cursor = found.stops().into_iter().next();
                this.found = Some(found);
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            });
            let (Ok(()), Some((names, lines))) = (shown, more) else { return };
            let Ok((names, lines)) = this.update(cx, |_, cx| (cx.ask(names), cx.ask(lines))) else { return };
            let (names, lines) = (names.await, lines.await);
            let _ = this.update(cx, |this, cx| {
                let Some(found) = &mut this.found else { return };
                found.waits = false;
                if let Ok(Reply::Symbols(names)) = names {
                    let with_icon = |name: Symbol| {
                        let icon = FileIcon::of(&name.path);
                        (name, icon)
                    };
                    found.names = names.into_iter().map(with_icon).collect();
                }
                if let Ok(Reply::Places(lines)) = lines {
                    found.lines = lines;
                }
                found.arrange(groups);
                if this.cursor.is_none() {
                    this.cursor = found.stops().into_iter().next();
                }
                cx.notify();
            });
        });
    }

    /// The engine knows the files of the main folders. A new file of a worktree is only in its changes.
    fn known_files(&self, mut files: Vec<FoundFile>, name: &str, cx: &App) -> Vec<(FoundFile, FileIcon)> {
        files.retain(|file| self.scope.has(&file.repo));
        files.iter_mut().for_each(|file| file.repo = self.scope.place(&file.repo));
        if self.scope.is_page() {
            let changed = self.changes.read(cx).files().filter(|(_, file)| file.status != FileStatus::Deleted);
            for (repo, file) in changed.filter(|(_, file)| file.path.to_lowercase().contains(name)) {
                if !files.iter().any(|known| known.repo == *repo && known.path == file.path) {
                    files.insert(0, FoundFile { repo: repo.clone(), path: file.path.clone(), hits: Vec::new() });
                }
            }
        }
        let with_icon = |file: FoundFile| {
            let icon = FileIcon::of(&file.path);
            (file, icon)
        };
        files.into_iter().map(with_icon).collect()
    }

    pub(super) fn enter_found(&mut self, stop: Stop, window: &mut Window, cx: &mut Context<Self>) {
        let at = match &stop {
            Stop::Name(_, line) => Some((*line, 1)),
            Stop::Line(_, line, column) => Some((*line, *column)),
            _ => self.found.as_ref().and_then(|found| found.at).map(|line| (line, 1)),
        };
        if let (Stop::More(key), Some(found)) = (&stop, &mut self.found) {
            found.whole.insert(key.clone());
            found.arrange(true);
            return cx.notify();
        }
        let (repo, path) = stop.key().clone();
        self.clear(window, cx);
        cx.emit(Wish::File { repo, path, at });
    }

    /// Opens a folder in the tree and puts the cursor on it.
    pub fn look_in(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        self.clear(window, cx);
        for folder in super::parents(&key.1).chain([key.1.clone()]) {
            self.open(&(key.0.clone(), folder), cx);
        }
        self.build(cx);
        self.sought = Some(key.clone());
        self.scroll_to_sought();
        self.cursor = Some(Stop::Node(key));
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// `None` until the folder is read. A folder that nobody can read has nothing.
    pub fn has_at_root(&self, repo: &RepoId, name: &str) -> Option<bool> {
        let root = (repo.clone(), String::new());
        (!self.tree.waits(&root)).then(|| self.tree.has(&root, name))
    }

    /// The folders that are open, for the explorer of another copy.
    pub fn opened(&self) -> Vec<Key> {
        let open = |node: &&super::Node| matches!(node.kind, Kind::Folder { open: true });
        self.nodes.iter().filter(open).map(|node| node.key.clone()).collect()
    }

    pub fn open_like(&mut self, folders: Vec<Key>, cx: &mut Context<Self>) {
        for (repo, folder) in folders {
            self.open(&(self.scope.place(&repo), folder), cx);
        }
        self.build(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(path: &str, line: u32) -> Place {
        Place { repo: "repo".into(), path: path.into(), line, column: 1, text: String::new() }
    }

    #[test]
    fn the_file_with_the_most_lines_comes_first_and_hides_its_rest() {
        let lines = [line("a.ts", 1)].into_iter().chain((1..=7).map(|number| line("src/b.ts", number)));
        let mut found = Found { lines: lines.collect(), ..Found::default() };
        found.arrange(true);
        assert_eq!(found.rows[0], Hit::Title("b.ts".into(), Some(7)));
        assert_eq!(found.rows[LINES + 1], Hit::More(("repo".into(), "src/b.ts".into()), 2));
        assert_eq!(found.rows[LINES + 2], Hit::Title("a.ts".into(), Some(1)));
        assert_eq!(found.stops().len(), LINES + 2, "a title is not a stop");
        found.whole.insert(("repo".into(), "src/b.ts".into()));
        found.arrange(true);
        assert_eq!(found.stops().len(), 8);
        assert_eq!(found.row_of(&Stop::Line(("repo".into(), "a.ts".into()), 1, 1)), Some(9));
    }

    #[test]
    fn a_name_can_have_a_line() {
        assert_eq!(place_in("client.ts:12"), ("client.ts", Some(12)));
        assert_eq!(place_in("a::b"), ("a::b", None));
        assert_eq!(place_in("client.ts"), ("client.ts", None));
    }
}
