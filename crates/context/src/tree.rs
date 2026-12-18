//! The folders and the files of a repository, without what Git ignores.

use ignore::WalkBuilder;
use std::path::Path;

/// A larger repository shows only its first entries, so a scan has a known maximum time.
const MAX_ENTRIES: usize = 200_000;

#[derive(Debug, Default)]
pub struct Tree {
    /// Relative to the root. The empty string is the root.
    pub folders: Vec<String>,
    pub files: Vec<String>,
}

impl Tree {
    /// Git reads the ignore files of the repository only. The walk starts at the root and reads no ignore file
    /// above it: a parent folder can ignore all the repository, as a monorepo does with the clones that it holds.
    pub fn read(root: &Path, folder: &str) -> Self {
        let mut tree = Self::default();
        let inside = |path: &str| folder.is_empty() || path == folder || is_below(path, folder);
        let root_path = root.to_path_buf();
        let wanted = folder.to_string();
        let walk = WalkBuilder::new(root)
            .hidden(false)
            .require_git(false)
            .parents(false)
            .filter_entry(move |entry| {
                let name = entry.file_name();
                let copies = name == "worktrees" && entry.path().parent().is_some_and(|p| p.ends_with(".claude"));
                let on_way = crate::place::inside(entry.path(), &root_path).is_some_and(|path| {
                    wanted.is_empty() || path == wanted || is_below(&path, &wanted) || is_below(&wanted, &path)
                });
                name != ".git" && name != "node_modules" && !copies && on_way
            })
            .build();
        for entry in walk.flatten().take(MAX_ENTRIES) {
            let Some(path) = crate::place::inside(entry.path(), root).filter(|path| inside(path)) else { continue };
            match entry.file_type() {
                Some(kind) if kind.is_dir() => tree.folders.push(path),
                Some(_) => tree.files.push(path),
                None => {}
            }
        }
        tree.folders.sort_unstable();
        tree.files.sort_unstable();
        tree
    }

    /// The files below `folder`, at any depth. The empty string is the root.
    pub fn below<'a>(&'a self, folder: &'a str) -> impl Iterator<Item = &'a String> {
        let start = if folder.is_empty() { 0 } else { self.files.partition_point(|file| file.as_str() < folder) };
        self.files[start..]
            .iter()
            .take_while(move |file| folder.is_empty() || file.starts_with(folder))
            .filter(move |file| folder.is_empty() || file[folder.len()..].starts_with('/'))
    }

    /// The files of `folder`, without the files of its subfolders.
    pub fn direct<'a>(&'a self, folder: &'a str) -> impl Iterator<Item = &'a String> {
        self.files.iter().filter(move |file| crate::place::folder_of(file) == folder)
    }
}

/// `path` is in `folder`, at any depth. The empty folder is the root.
fn is_below(path: &str, folder: &str) -> bool {
    folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;

    #[test]
    fn skips_what_git_ignores_and_the_worktrees_of_claude() {
        let dir = Files::new(&[
            (".gitignore", "out/\n"),
            ("out/a.md", ""),
            ("src/b.ts", ""),
            ("node_modules/x/c.js", ""),
            (".claude/worktrees/w/src/b.ts", ""),
            (".claude/rules/r.md", ""),
        ]);
        let tree = Tree::read(dir.path(), "");
        assert_eq!(tree.files, [".claude/rules/r.md", ".gitignore", "src/b.ts"]);
        assert_eq!(tree.folders, ["", ".claude", ".claude/rules", "src"]);
        assert_eq!(Tree::read(dir.path(), "src").files, ["src/b.ts"]);
        assert_eq!(tree.direct("").count(), 1);
    }

    #[test]
    fn a_parent_folder_that_ignores_all_does_not_hide_the_repository() {
        let dir = Files::new(&[
            ("mono/.gitignore", "*\n!.gitignore\n"),
            ("mono/repo/.gitignore", "out/\n"),
            ("mono/repo/src/deep/a.ts", ""),
            ("mono/repo/out/b.ts", ""),
            ("mono/repo/web/c.ts", ""),
        ]);
        let root = dir.path().join("mono/repo");
        assert_eq!(Tree::read(&root, "").files, [".gitignore", "src/deep/a.ts", "web/c.ts"]);
        let deep = Tree::read(&root, "src/deep");
        assert_eq!((deep.files, deep.folders), (vec!["src/deep/a.ts".to_string()], vec!["src/deep".to_string()]));
    }

    #[test]
    fn below_a_folder_are_its_files_and_not_the_ones_of_a_folder_with_a_longer_name() {
        let dir = Files::new(&[
            ("src/a.ts", ""),
            ("src/deep/b.ts", ""),
            ("src-old/c.ts", ""),
            ("src2/d.ts", ""),
            ("e.ts", ""),
        ]);
        let tree = Tree::read(dir.path(), "");
        assert_eq!(tree.below("src").collect::<Vec<_>>(), ["src/a.ts", "src/deep/b.ts"]);
        assert_eq!(tree.below("src/deep").collect::<Vec<_>>(), ["src/deep/b.ts"]);
        assert_eq!(tree.below("").count(), 5);
        assert_eq!(tree.below("missing").count(), 0);
    }
}
