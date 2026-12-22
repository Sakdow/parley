//! The search of a text in the files: the options, then the lines grouped by file.

use super::find::Entry;
use protocol::{Grep, Place, RepoId};
use std::ops::Range;
use ui::FileIcon;

/// More lines do not help the user. The palette says that it stopped here.
pub const LIMIT: u32 = 500;
/// A shorter text is in each line of each file.
const SHORTEST: usize = 2;
const LINE: usize = 240;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub case: bool,
    pub word: bool,
    pub regex: bool,
}

pub fn query(text: &str, globs: &str, options: Options, repos: Vec<RepoId>) -> Option<Grep> {
    (text.trim().chars().count() >= SHORTEST && !repos.is_empty()).then(|| Grep {
        repos,
        pattern: text.into(),
        regex: options.regex,
        case: options.case,
        word: options.word,
        globs: globs.split([',', ' ']).map(str::trim).filter(|glob| !glob.is_empty()).map(String::from).collect(),
        limit: LIMIT,
    })
}

/// The results in the order of the engine, with the name of each file above its lines.
pub fn entries(places: &[Place], text: &str, options: Options) -> Vec<Entry> {
    let mut entries = Vec::with_capacity(places.len() * 2);
    let mut at = 0;
    for group in places.chunk_by(|a, b| a.repo == b.repo && a.path == b.path) {
        let (folder, name) = group[0].path.rsplit_once('/').unwrap_or(("", &group[0].path));
        let icon = FileIcon::of(name);
        let (name, folder) = (name.to_string().into(), folder.to_string().into());
        entries.push(Entry::File { icon, name, folder, count: group.len() });
        for place in group {
            let (line, marks) = shown(place, text, options);
            entries.push(Entry::Line { at, number: place.line, text: line.into(), marks });
            at += 1;
        }
    }
    entries
}

/// The line without its indentation, cut near the result if it is very long.
fn shown(place: &Place, text: &str, options: Options) -> (String, Vec<Range<usize>>) {
    let start = byte_of(&place.text, place.column.saturating_sub(1));
    let indent = place.text.len() - place.text.trim_start().len();
    let mut from = indent.min(start);
    if start - from > LINE / 2 {
        from = floor(&place.text, start - LINE / 4);
    }
    let until = floor(&place.text, (from + LINE).min(place.text.len()));
    let line = place.text[from..until].trim_end();
    let head = if from > indent { "…" } else { "" };
    let shift = |at: usize| at - from + head.len();
    let line = format!("{head}{line}");
    // The engine gives only the start of a match, so an expression has no end to show.
    let mark = shift(start)..shift(start + text.len());
    let marks = if options.regex || line.get(mark.clone()).is_none() { Vec::new() } else { vec![mark] };
    (line, marks)
}

fn byte_of(text: &str, units: u32) -> usize {
    let mut seen = 0;
    for (at, letter) in text.char_indices() {
        if seen >= units {
            return at;
        }
        seen += letter.len_utf16() as u32;
    }
    text.len()
}

fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(path: &str, line: u32, column: u32, text: &str) -> Place {
        Place { repo: "r".into(), path: path.into(), line, column, text: text.into() }
    }

    #[test]
    fn the_lines_are_under_their_file() {
        let places = [place("src/a.ts", 1, 1, "page"), place("src/a.ts", 9, 3, "  page"), place("b.ts", 2, 1, "page")];
        let entries = entries(&places, "page", Options::default());
        let shape: Vec<_> = entries
            .iter()
            .map(|entry| match entry {
                Entry::File { name, count, .. } => format!("{name} {count}"),
                Entry::Line { at, number, .. } => format!("{at} {number}"),
                _ => String::new(),
            })
            .collect();
        assert_eq!(shape, ["a.ts 2", "0 1", "1 9", "b.ts 1", "2 2"]);
    }

    #[test]
    fn a_mark_is_at_its_place() {
        let options = Options::default();
        let marked = |place: &Place| {
            let (text, marks) = shown(place, "page", options);
            (text.to_string(), marks.first().map(|mark| text[mark.clone()].to_string()))
        };
        let page = Some("page".to_string());
        assert_eq!(marked(&place("a", 1, 11, "    const page = 1;")), ("const page = 1;".into(), page.clone()));
        // The column counts UTF-16 units, and « é » takes two bytes.
        assert_eq!(marked(&place("a", 1, 3, "é page")), ("é page".into(), page));
        let expression = Options { regex: true, ..options };
        assert!(shown(&place("a", 1, 1, "page"), "pa.e", expression).1.is_empty());
    }

    #[test]
    fn a_very_long_line_shows_its_result() {
        let text = format!("{}page{}", "é".repeat(2_000), "é".repeat(2_000));
        let (line, marks) = shown(&place("a", 1, 2_001, &text), "page", Options::default());
        assert!(line.starts_with('…') && line.len() < LINE + 8);
        assert_eq!(&line[marks[0].clone()], "page");
    }

    #[test]
    fn a_search_needs_two_letters_and_a_repo() {
        let repos = vec![RepoId::from("r")];
        assert!(query("p", "", Options::default(), repos.clone()).is_none());
        assert!(query("page", "", Options::default(), Vec::new()).is_none());
        let grep = query("page", "*.ts, !dist", Options::default(), repos).expect("a search");
        assert_eq!(grep.globs, ["*.ts", "!dist"]);
    }
}
