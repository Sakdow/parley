//! The places of the engine start at 1 and count UTF-16 units. The places of the editor are bytes.

use gpui_kit::component::input::{Position, Rope, RopeExt as _};
use protocol::TextEdit;
use std::ops::Range;

/// The byte of a place. A place after the end of its line becomes the end of the line.
pub fn offset(text: &Rope, (line, column): (u32, u32)) -> usize {
    let row = (line.max(1) as usize - 1).min(text.lines_len().saturating_sub(1));
    let mut units = column.max(1) - 1;
    let mut at = text.line_start_offset(row);
    for letter in text.slice_line(row).chars() {
        let size = letter.len_utf16() as u32;
        if units < size || letter == '\n' {
            break;
        }
        units -= size;
        at += letter.len_utf8();
    }
    at
}

pub fn place(text: &Rope, offset: usize) -> (u32, u32) {
    let offset = offset.min(text.len());
    let row = text.offset_to_point(offset).row;
    let start = text.line_start_offset(row);
    let before = text.slice(start..offset).chars().map(|letter| letter.len_utf16() as u32).sum::<u32>();
    (row as u32 + 1, before + 1)
}

pub fn position(text: &Rope, place: (u32, u32)) -> Position {
    text.offset_to_position(offset(text, place))
}

pub fn line(text: &Rope, row: usize) -> String {
    text.slice_line(row).to_string()
}

/// The bytes of each edit, the last one first, so that an edit does not move those that follow.
pub fn ranges(text: &Rope, edits: &[TextEdit]) -> Vec<(Range<usize>, String)> {
    let mut ranges: Vec<_> = edits
        .iter()
        .map(|edit| {
            let from = offset(text, edit.from);
            (from..offset(text, edit.to).max(from), edit.text.clone())
        })
        .collect();
    ranges.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
    ranges
}

/// The part that differs, in each text. `None` if the texts are equal.
pub fn difference(old: &Rope, new: &Rope) -> Option<(Range<usize>, Range<usize>)> {
    let (old, new) = (old.to_string(), new.to_string());
    if old == new {
        return None;
    }
    let same = |pair: &(u8, u8)| pair.0 == pair.1;
    let mut start = old.bytes().zip(new.bytes()).take_while(same).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let most = old.len().min(new.len()) - start;
    let mut end = old.bytes().rev().zip(new.bytes().rev()).take(most).take_while(same).count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    Some((start..old.len() - end, start..new.len() - end))
}

/// The name of the language of a file, as people write it.
pub fn language(path: &str) -> &'static str {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name {
        "Dockerfile" => return "Docker",
        "Makefile" => return "Make",
        _ => {}
    }
    match name.rsplit_once('.').map_or("", |(_, end)| end) {
        "ts" | "mts" | "cts" => "TypeScript",
        "tsx" => "TypeScript React",
        "js" | "mjs" | "cjs" => "JavaScript",
        "jsx" => "JavaScript React",
        "rs" => "Rust",
        "py" => "Python",
        "go" => "Go",
        "json" => "JSON",
        "yml" | "yaml" => "YAML",
        "toml" => "TOML",
        "md" | "markdown" => "Markdown",
        "mmd" | "mermaid" => "Mermaid",
        "html" => "HTML",
        "css" => "CSS",
        "scss" => "SCSS",
        "sql" => "SQL",
        "sh" | "bash" | "zsh" => "Shell",
        "java" => "Java",
        "kt" => "Kotlin",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" => "C++",
        "rb" => "Ruby",
        "php" => "PHP",
        "lua" => "Lua",
        "xml" => "XML",
        "svg" => "SVG",
        "graphql" | "gql" => "GraphQL",
        "tf" => "Terraform",
        _ => "Plain text",
    }
}

/// The name that the engine gives to the language server of a file.
pub fn server(path: &str) -> Option<&'static str> {
    match path.rsplit_once('.').map_or("", |(_, end)| end) {
        "ts" | "mts" | "cts" | "tsx" | "js" | "mjs" | "cjs" | "jsx" | "vue" => Some("TypeScript"),
        "py" | "pyi" => Some("Python"),
        "go" => Some("Go"),
        "rs" => Some("Rust"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_units_of_the_language_servers() {
        let text = Rope::from("a\nété 🎉 ok\n");
        assert_eq!(offset(&text, (2, 1)), 2);
        assert_eq!(offset(&text, (2, 5)), 2 + "été ".len());
        assert_eq!(offset(&text, (2, 7)), 2 + "été 🎉".len());
        assert_eq!(place(&text, 2 + "été 🎉".len()), (2, 7));
        assert_eq!(offset(&text, (2, 900)), 2 + "été 🎉 ok".len());
        assert_eq!(offset(&text, (900, 1)), text.len());
        assert_eq!(place(&text, 0), (1, 1));
    }

    #[test]
    fn finds_only_what_differs() {
        let difference = |old: &str, new: &str| difference(&Rope::from(old), &Rope::from(new));
        assert_eq!(difference("a\nb\nc", "a\nb\nc"), None);
        assert_eq!(difference("a\nb\nc", "a\nB\nc"), Some((2..3, 2..3)));
        assert_eq!(difference("aaa", "aa"), Some((2..3, 2..2)));
        assert_eq!(difference("é", "è"), Some((0..2, 0..2)), "two letters that share their first byte");
        assert_eq!(difference("", "x"), Some((0..0, 0..1)));
    }

    #[test]
    fn edits_come_from_the_end() {
        let text = Rope::from("let a = a;\n");
        let edit = |from, to| TextEdit { path: "x".into(), from: (1, from), to: (1, to), text: "total".into() };
        let ranges = ranges(&text, &[edit(5, 6), edit(9, 10)]);
        assert_eq!(ranges.iter().map(|(range, _)| range.clone()).collect::<Vec<_>>(), vec![8..9, 4..5]);
    }
}
