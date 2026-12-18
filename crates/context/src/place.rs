//! How a path shows: relative to its repository, `~/...` for the home folder, or absolute.

use protocol::Repo;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

/// The file behind the symbolic links. Claude Code names this path in its hooks.
pub(crate) fn real(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// With `/` between the parts. `None` if `path` is not in `base`.
pub(crate) fn inside(path: &Path, base: &Path) -> Option<String> {
    let rest = path.strip_prefix(base).ok()?;
    Some(rest.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

pub(crate) fn shown(path: &Path, home: &Path, repos: &[Repo]) -> String {
    let closest = repos
        .iter()
        .filter_map(|repo| inside(path, &repo.path).or_else(|| inside(path, &real(&repo.path))))
        .min_by_key(String::len);
    closest
        .or_else(|| inside(path, home).or_else(|| inside(path, &real(home))).map(|rest| format!("~/{rest}")))
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// The name of a file for a reader. `CLAUDE.md` alone says nothing, so it comes with its folder.
pub(crate) fn short(path: &Path) -> String {
    let name = |path: Option<&Path>| path.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned());
    let file = name(Some(path)).unwrap_or_default();
    let generic = ["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md"].contains(&file.as_str());
    match name(path.parent()).filter(|_| generic) {
        Some(folder) => format!("{folder}/{file}"),
        None => file,
    }
}

/// Removes `.` and `..` without a look at the disk. `None` if the path goes above its start.
pub(crate) fn normal(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            part => out.push(part),
        }
    }
    Some(out)
}

/// The folder of a relative path. Empty for the root.
pub(crate) fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// `folder` is `base` or is in it. The empty string is the root.
pub(crate) fn within(folder: &str, base: &str) -> bool {
    base.is_empty() || folder == base || folder.strip_prefix(base).is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures::repo;

    #[test]
    fn the_closest_repository_names_the_path() {
        let repos = [repo("all", "/w/all"), repo("sub", "/w/all/sub")];
        let show = |path: &str| shown(Path::new(path), Path::new("/h/me"), &repos);
        assert_eq!(show("/w/all/a/b.md"), "a/b.md");
        assert_eq!(show("/w/all/sub/CLAUDE.md"), "CLAUDE.md");
        assert_eq!(show("/h/me/.claude/rules/a.md"), "~/.claude/rules/a.md");
        assert_eq!(show("/etc/x.md"), "/etc/x.md");
    }

    #[test]
    fn a_generic_name_comes_with_its_folder() {
        assert_eq!(short(Path::new("/w/shop/CLAUDE.md")), "shop/CLAUDE.md");
        assert_eq!(short(Path::new("/h/.claude/rules/front.md")), "front.md");
    }

    #[test]
    fn folders() {
        assert!(within("a/b", "a") && within("a", "a") && within("a", ""));
        assert!(!within("ab", "a") && !within("", "a"));
        assert_eq!((folder_of("a/b/c.md"), folder_of("c.md")), ("a/b", ""));
        assert_eq!(normal(Path::new("a/./b/../c")), Some(PathBuf::from("a/c")));
        assert_eq!(normal(Path::new("a/../../c")), None);
    }
}
