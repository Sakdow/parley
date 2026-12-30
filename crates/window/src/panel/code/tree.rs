//! The folders that the user opened, as one flat list of rows.

use protocol::{RepoId, RuleMark, TreeEntry};
use std::collections::{HashMap, HashSet};
use ui::FileIcon;

/// A folder of a repository. The root has an empty path.
pub type Key = (RepoId, String);

#[derive(Debug, Clone, PartialEq)]
pub enum Folder {
    Loading,
    Failed,
    Ready(Vec<TreeEntry>),
}

#[derive(Default)]
pub struct Tree {
    folders: HashMap<Key, Folder>,
    open: HashSet<Key>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub key: Key,
    pub name: String,
    pub depth: usize,
    pub kind: Kind,
    pub icon: FileIcon,
    pub changed: bool,
    pub ignored: bool,
    pub rule: Option<RuleMark>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder {
        open: bool,
    },
    File,
    /// A folder without a row of its own inside.
    Empty,
    Waiting,
    Failed,
}

impl Node {
    pub fn is_real(&self) -> bool {
        matches!(self.kind, Kind::Folder { .. } | Kind::File)
    }
}

/// A path after the new name of an entry. `None` if the path is not in this entry.
pub fn moved(path: &str, from: &str, to: &str) -> Option<String> {
    let rest = path.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{to}{rest}"))
}

/// The folder of a path. An entry of the root has an empty one.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// The folders above a path, from the root.
pub fn parents(path: &str) -> impl Iterator<Item = String> + '_ {
    std::iter::once(String::new()).chain(path.match_indices('/').map(|(at, _)| path[..at].to_string()))
}

impl Tree {
    pub fn is_open(&self, key: &Key) -> bool {
        self.open.contains(key)
    }

    /// True if the content of the folder must be asked.
    pub fn open(&mut self, key: &Key) -> bool {
        self.open.insert(key.clone());
        let asks = !matches!(self.folders.get(key), Some(Folder::Ready(_) | Folder::Loading));
        if asks {
            self.folders.insert(key.clone(), Folder::Loading);
        }
        asks
    }

    pub fn close(&mut self, key: &Key) {
        self.open.remove(key);
    }

    /// The open folders of an entry stay open under its new name. The result is the folders to ask again.
    pub fn rename(&mut self, repo: &RepoId, from: &str, to: &str) -> Vec<Key> {
        let old: Vec<Key> = self.folders.keys().filter(|key| key.0 == *repo).cloned().collect();
        let mut asks = Vec::new();
        for key in old {
            let Some(path) = moved(&key.1, from, to) else { continue };
            self.folders.remove(&key);
            if self.open.remove(&key) {
                let new = (key.0, path);
                self.folders.insert(new.clone(), Folder::Loading);
                self.open.insert(new.clone());
                asks.push(new);
            }
        }
        asks
    }

    pub fn set(&mut self, key: Key, folder: Folder) {
        self.folders.insert(key, folder);
    }

    pub fn waits(&self, key: &Key) -> bool {
        matches!(self.folders.get(key), None | Some(Folder::Loading))
    }

    pub fn has(&self, key: &Key, name: &str) -> bool {
        matches!(self.folders.get(key), Some(Folder::Ready(entries)) if entries.iter().any(|entry| entry.name == name))
    }

    /// The known folders of a repository that contain one of these paths.
    pub fn stale(&self, repo: &RepoId, paths: &[String]) -> Vec<Key> {
        let above: HashSet<String> = paths.iter().flat_map(|path| parents(path)).collect();
        self.folders.keys().filter(|(other, folder)| other == repo && above.contains(folder)).cloned().collect()
    }

    pub fn known(&self) -> Vec<Key> {
        self.folders.keys().cloned().collect()
    }

    /// `roots` gives each repository with its name and its mark.
    pub fn nodes(&self, roots: impl IntoIterator<Item = (RepoId, String, Option<RuleMark>)>) -> Vec<Node> {
        let mut nodes = Vec::new();
        for (repo, name, rule) in roots {
            let key = (repo, String::new());
            let open = self.open.contains(&key);
            nodes.push(Node {
                key: key.clone(),
                name,
                depth: 0,
                kind: Kind::Folder { open },
                // A repository can have the name of a folder, such as `docs`.
                icon: FileIcon::folder("", open),
                changed: false,
                ignored: false,
                rule,
            });
            self.add(&key, 1, &mut nodes);
        }
        nodes
    }

    fn add(&self, key: &Key, depth: usize, nodes: &mut Vec<Node>) {
        if !self.open.contains(key) {
            return;
        }
        let note = |kind| Node {
            key: key.clone(),
            name: String::new(),
            depth,
            kind,
            icon: FileIcon::File,
            changed: false,
            ignored: false,
            rule: None,
        };
        match self.folders.get(key) {
            None | Some(Folder::Loading) => nodes.push(note(Kind::Waiting)),
            Some(Folder::Failed) => nodes.push(note(Kind::Failed)),
            Some(Folder::Ready(entries)) if entries.is_empty() => nodes.push(note(Kind::Empty)),
            Some(Folder::Ready(entries)) => {
                for entry in entries {
                    let inside = (key.0.clone(), entry.path.clone());
                    let open = self.open.contains(&inside);
                    let (kind, icon) = match entry.dir {
                        true => (Kind::Folder { open }, FileIcon::folder(&entry.name, open)),
                        false => (Kind::File, FileIcon::of(&entry.name)),
                    };
                    nodes.push(Node {
                        key: inside.clone(),
                        name: entry.name.clone(),
                        depth,
                        kind,
                        icon,
                        changed: entry.changed,
                        ignored: entry.ignored,
                        rule: entry.rule,
                    });
                    if entry.dir {
                        self.add(&inside, depth + 1, nodes);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, dir: bool) -> TreeEntry {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        TreeEntry { name, path: path.into(), dir, ignored: false, rule: None, changed: false }
    }

    fn rows(tree: &Tree) -> Vec<(usize, String)> {
        let roots = [("r".into(), "repo".to_string(), None)];
        tree.nodes(roots).into_iter().map(|node| (node.depth, node.name)).collect()
    }

    fn key(folder: &str) -> Key {
        ("r".into(), folder.into())
    }

    #[test]
    fn a_folder_shows_its_content_only_when_it_is_open() {
        let mut tree = Tree::default();
        assert!(tree.open(&key("")));
        assert_eq!(rows(&tree), [(0, "repo".into()), (1, String::new())], "the content comes later");
        tree.set(key(""), Folder::Ready(vec![entry("src", true), entry("a.ts", false)]));
        assert!(tree.open(&key("src")));
        tree.set(key("src"), Folder::Ready(vec![entry("src/b.ts", false)]));
        assert_eq!(rows(&tree), [(0, "repo".into()), (1, "src".into()), (2, "b.ts".into()), (1, "a.ts".into())]);
        tree.close(&key("src"));
        assert_eq!(rows(&tree).len(), 3);
        assert!(!tree.open(&key("src")), "a folder that the app already knows opens without a question");
    }

    #[test]
    fn a_row_has_the_icon_of_its_name() {
        let mut tree = Tree::default();
        tree.open(&key(""));
        tree.set(key(""), Folder::Ready(vec![entry("docs", true), entry("src", true), entry("db.test.ts", false)]));
        tree.open(&key("src"));
        let roots = [("r".into(), "docs".to_string(), None)];
        let icons: Vec<FileIcon> = tree.nodes(roots).iter().map(|node| node.icon).collect();
        let expected = [
            FileIcon::FolderOpen,
            FileIcon::FolderDocs,
            FileIcon::FolderSrcOpen,
            FileIcon::File,
            FileIcon::TypescriptTest,
        ];
        assert_eq!(icons, expected, "the root is a plain folder, and a folder that waits has a row without a file");
    }

    #[test]
    fn a_file_makes_only_its_folders_stale() {
        let mut tree = Tree::default();
        for folder in ["", "src", "docs"] {
            tree.set(key(folder), Folder::Ready(Vec::new()));
        }
        let mut stale = tree.stale(&"r".into(), &["src/b.ts".into()]);
        stale.sort();
        assert_eq!(stale, [key(""), key("src")]);
    }

    #[test]
    fn an_open_folder_stays_open_under_its_new_name() {
        let mut tree = Tree::default();
        for folder in ["src", "src/a", "srcs"] {
            tree.open(&key(folder));
            tree.set(key(folder), Folder::Ready(Vec::new()));
        }
        let mut asks = tree.rename(&"r".into(), "src", "lib");
        asks.sort();
        assert_eq!(asks, [key("lib"), key("lib/a")]);
        assert!(tree.is_open(&key("lib/a")) && tree.is_open(&key("srcs")) && !tree.is_open(&key("src")));
    }

    #[test]
    fn the_parents_start_at_the_root() {
        assert_eq!(parents("a/b/c.ts").collect::<Vec<_>>(), ["", "a", "a/b"]);
        assert_eq!(parents("c.ts").collect::<Vec<_>>(), [""]);
    }
}
