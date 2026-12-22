//! Where a link of a text goes: the browser, a title of the same page, or a file of the repository.

use gpui_kit::{Action, SharedString};
use std::path::{Component, Path};

/// Opens a file that a text names. A path without a root starts in the repository of the thread. The window does it.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = prose, no_json)]
pub struct OpenPath {
    pub path: SharedString,
    /// From 1.
    pub line: Option<u32>,
}

#[derive(Debug, PartialEq)]
pub enum Link {
    Web,
    Title(String),
    File { path: String, line: Option<u32> },
}

/// `None` for a link that must not leave the app, such as `javascript:`.
pub fn read(url: &str) -> Option<Link> {
    if let Some(title) = url.strip_prefix('#') {
        return Some(Link::Title(decoded(title).to_lowercase()));
    }
    let url = url.strip_prefix("file://").unwrap_or(url);
    let (path, fragment) = url.split_once('#').map_or((url, None), |(path, fragment)| (path, Some(fragment)));
    let mut line = fragment.and_then(|fragment| number(fragment.strip_prefix('L')?));
    let mut path = path;
    if let Some((start, end)) = path.split_once(':') {
        match number(end) {
            Some(number) => (path, line) = (start, Some(number)),
            None if ["http", "https", "mailto"].iter().any(|known| start.eq_ignore_ascii_case(known)) => {
                return Some(Link::Web);
            }
            None => return None,
        }
    }
    (!path.is_empty()).then(|| Link::File { path: decoded(path), line })
}

/// The number that starts `12:4` or `12-L20`.
fn number(text: &str) -> Option<u32> {
    let end = text.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(text.len());
    let (digits, rest) = text.split_at_checked(end)?;
    (rest.is_empty() || rest.starts_with([':', '-'])).then(|| digits.parse().ok()).flatten()
}

fn decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        let code = (*first == b'%').then(|| after.get(..2)).flatten();
        let code = code.and_then(|code| u8::from_str_radix(std::str::from_utf8(code).ok()?, 16).ok());
        match code {
            Some(byte) => {
                bytes.push(byte);
                rest = after.get(2..).unwrap_or_default();
            }
            None => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.into())
}

/// The path in the repository of a file that a page of `folder` names. A path that starts with `/` starts at the root
/// of the repository. A `/` at the end stays. `None` if the path leaves the repository.
pub fn inside(folder: &str, path: &str) -> Option<String> {
    let (folder, path) = if let Some(path) = path.strip_prefix('/') { ("", path) } else { (folder, path) };
    let mut parts: Vec<&str> = Vec::new();
    for part in Path::new(folder).components().chain(Path::new(path).components()) {
        match part {
            Component::Normal(part) => parts.push(part.to_str()?),
            Component::ParentDir => drop(parts.pop()?),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    let end = if path.ends_with('/') && !parts.is_empty() { "/" } else { "" };
    Some(parts.join("/") + end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, line: Option<u32>) -> Option<Link> {
        Some(Link::File { path: path.into(), line })
    }

    #[test]
    fn a_link_says_where_it_goes() {
        assert_eq!(read("https://example.com/a#b"), Some(Link::Web));
        assert_eq!(read("mailto:a@example.com"), Some(Link::Web));
        assert_eq!(read("#How-it%20works"), Some(Link::Title("how-it works".into())));
        assert_eq!(read("docs/a%20b.md#title"), file("docs/a b.md", None));
        assert_eq!(read("src/main.rs:12:4"), file("src/main.rs", Some(12)));
        assert_eq!(read("main.rs:12"), file("main.rs", Some(12)));
        assert_eq!(read("src/main.rs#L12-L20"), file("src/main.rs", Some(12)));
        assert_eq!(read("file:///tmp/a.rs"), file("/tmp/a.rs", None));
        for refused in ["javascript:alert(1)", "vscode://file/a", "", "ssh:12a"] {
            assert_eq!(read(refused), None, "{refused}");
        }
    }

    #[test]
    fn a_path_stays_in_its_repository() {
        assert_eq!(inside("docs", "a.png").as_deref(), Some("docs/a.png"));
        assert_eq!(inside("docs/deep", "../a/./b.md").as_deref(), Some("docs/a/b.md"));
        assert_eq!(inside("docs", "/README.md").as_deref(), Some("README.md"));
        assert_eq!(inside("docs", "deep/").as_deref(), Some("docs/deep/"));
        assert_eq!(inside("docs", "../../secret"), None);
    }
}
