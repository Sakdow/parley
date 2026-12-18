use crate::gitdir::GitDir;
use crate::{Cancel, parallel};
use ignore::Match;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::Path;
use std::sync::Arc;

/// The ignore rules in force in a folder. The nearest file decides first, as in Git: the files of the folders from the
/// inside to the root, then `info/exclude`, then the global file of the user.
#[derive(Debug, Clone)]
pub(crate) struct Rules(Option<Arc<Level>>);

#[derive(Debug)]
struct Level {
    own: Gitignore,
    above: Rules,
}

impl Rules {
    /// The rules that come from outside the files of the repository.
    fn outside(root: &Path) -> Self {
        let (global, _) = GitignoreBuilder::new(root).build_global();
        let mut exclude = GitignoreBuilder::new(root);
        if let Some(git) = GitDir::find(root) {
            exclude.add(git.common.join("info/exclude"));
        }
        let rules = Self(None).with(global);
        match exclude.build() {
            Ok(exclude) => rules.with(exclude),
            Err(_) => rules,
        }
    }

    /// The rules inside a folder of the repository, or `None` if Git does not look inside it.
    pub fn inside(root: &Path, folder: &str) -> Option<Self> {
        let mut rules = Self::outside(root).enter(root);
        for (end, _) in folder.match_indices('/').chain([(folder.len(), "")]).filter(|(end, _)| *end > 0) {
            let path = root.join(&folder[..end]);
            if path.file_name().is_some_and(|name| name == ".git") || rules.ignore(&path, true) || is_repository(&path)
            {
                return None;
            }
            rules = rules.enter(&path);
        }
        Some(rules)
    }

    pub fn enter(&self, folder: &Path) -> Self {
        self.with(Gitignore::new(folder.join(GITIGNORE)).0)
    }

    fn with(&self, own: Gitignore) -> Self {
        if own.is_empty() { self.clone() } else { Self(Some(Arc::new(Level { own, above: self.clone() }))) }
    }

    /// The folders above `path` are not in the answer.
    pub fn ignore(&self, path: &Path, folder: bool) -> bool {
        let mut rules = self;
        while let Some(level) = &rules.0 {
            match level.own.matched(path, folder) {
                Match::Ignore(_) => return true,
                Match::Whitelist(_) => return false,
                Match::None => rules = &level.above,
            }
        }
        false
    }
}

pub(crate) const GITIGNORE: &str = ".gitignore";

/// The content of a folder without the ignored entries, `.git` and the other repositories. The paths start at the root of
/// the repository and use `/`.
#[derive(Debug, Default)]
pub(crate) struct Listing {
    pub files: Vec<String>,
    /// Symbolic links to a file.
    pub links: Vec<String>,
    pub folders: Vec<(String, Rules)>,
}

/// `rules` are the rules inside the folder. A path that is not UTF-8 is absent, because the protocol cannot name it.
pub(crate) fn list(root: &Path, folder: &str, rules: &Rules) -> Listing {
    let mut listing = Listing::default();
    let Ok(entries) = std::fs::read_dir(root.join(folder)) else { return listing };
    for entry in entries.flatten() {
        let (Ok(kind), Ok(name)) = (entry.file_type(), entry.file_name().into_string()) else { continue };
        let path = entry.path();
        if name == ".git" || rules.ignore(&path, kind.is_dir()) || kind.is_dir() && is_repository(&path) {
            continue;
        }
        let name = join(folder, &name);
        if kind.is_dir() {
            listing.folders.push((name, rules.enter(&path)));
        } else if kind.is_file() {
            listing.files.push(name);
        } else if kind.is_symlink() && path.is_file() {
            listing.links.push(name);
        }
    }
    listing
}

/// The listings of a folder and of all the folders below it, in no useful order.
pub(crate) fn walk(root: &Path, folder: &str, cancel: &Cancel) -> Vec<Listing> {
    let mut listings = Vec::new();
    let mut level: Vec<(String, Rules)> =
        Rules::inside(root, folder).map(|rules| (folder.to_owned(), rules)).into_iter().collect();
    while !level.is_empty() && !cancel.is_cancelled() {
        let found = parallel::map(
            &level,
            || cancel.is_cancelled(),
            || (),
            |_, (folder, rules)| Some(list(root, folder, rules)),
        );
        level.clear();
        for (_, mut listing) in found {
            level.append(&mut listing.folders);
            listings.push(listing);
        }
    }
    listings
}

pub(crate) fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") }
}

/// The folder of a path and its last name.
pub(crate) fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

pub(crate) fn is_below(path: &str, folder: &str) -> bool {
    folder.is_empty() || path.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
}

pub(crate) fn is_repository(folder: &Path) -> bool {
    folder.join(".git").exists()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn files(root: &Path, folder: &str) -> Vec<String> {
        let mut files: Vec<_> = walk(root, folder, &Cancel::default()).into_iter().flat_map(|l| l.files).collect();
        files.sort();
        files
    }

    fn write(root: &Path, path: &str, text: &str) {
        fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        fs::write(root.join(path), text).unwrap();
    }

    #[test]
    fn the_nearest_rule_decides() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, ".gitignore", "*.out\n/build/\n!keep.out\n");
        write(root, "a/.gitignore", "!b.out\nlocal\n");
        for path in ["x.out", "keep.out", "build/x.rs", "a/b.out", "a/c.out", "a/local/x", "a/build/y", "local"] {
            write(root, path, "");
        }
        assert_eq!(files(root, ""), [".gitignore", "a/.gitignore", "a/b.out", "a/build/y", "keep.out", "local"]);
        assert_eq!(files(root, "a"), ["a/.gitignore", "a/b.out", "a/build/y"]);
        assert!(files(root, "build").is_empty());
        assert!(Rules::inside(root, "a/local/deep").is_none());
    }

    #[test]
    fn git_folders_and_other_repositories_are_absent() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for path in [".git/HEAD", "a/x", "sub/.git", "sub/x", "vendor/lib/.git/HEAD", "vendor/lib/x", ".hidden/x"] {
            write(root, path, "");
        }
        assert_eq!(files(root, ""), [".hidden/x", "a/x"]);
        assert!(files(root, "vendor/lib").is_empty());
        assert!(Rules::inside(root, ".git").is_none());
        assert!(Rules::inside(root, ".git/refs").is_none());
    }

    #[test]
    fn info_exclude_is_weaker_than_the_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, ".git/info/exclude", "*.out\n/notes\n");
        write(root, ".gitignore", "!keep.out\n");
        for path in ["x.out", "keep.out", "notes", "a/notes"] {
            write(root, path, "");
        }
        assert_eq!(files(root, ""), [".gitignore", "a/notes", "keep.out"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_to_files_are_apart_and_links_to_folders_are_absent() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write(root, "a/x", "");
        for (target, link) in [("a", "folder"), ("a/x", "file"), ("missing", "broken")] {
            std::os::unix::fs::symlink(target, root.join(link)).unwrap();
        }
        let listings = walk(root, "", &Cancel::default());
        assert_eq!(listings.iter().flat_map(|listing| &listing.links).collect::<Vec<_>>(), ["file"]);
        assert_eq!(files(root, ""), ["a/x"]);
    }

    #[test]
    fn a_cancelled_walk_gives_nothing() {
        let temp = tempfile::tempdir().unwrap();
        write(temp.path(), "a/x", "");
        let cancel = Cancel::default();
        cancel.cancel();
        assert!(walk(temp.path(), "", &cancel).is_empty());
    }
}
