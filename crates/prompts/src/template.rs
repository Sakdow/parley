//! The syntax of a text: `{{name}}` is a value, `{{#name}}…{{/name}}` shows only if the value is not empty,
//! `{{^name}}…{{/name}}` only if it is empty, and `{{! … }}` never. A section tag alone on its line takes the line with it.

use std::{borrow::Cow, collections::BTreeMap, fmt};

/// Why a text is not usable. The line starts at 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub line: u32,
    pub kind: ProblemKind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// No value has this name.
    Unknown,
    NotClosed,
    NotOpen,
    /// `{{` without `}}`.
    Unfinished,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { line, name, .. } = self;
        match self.kind {
            ProblemKind::Unknown => write!(f, "line {line}: no value has the name `{name}`"),
            ProblemKind::NotClosed => write!(f, "line {line}: the section `{name}` has no end"),
            ProblemKind::NotOpen => write!(f, "line {line}: the section `{name}` ends but does not start"),
            ProblemKind::Unfinished => write!(f, "line {line}: `{{{{` has no `}}}}`"),
        }
    }
}

impl std::error::Error for Problem {}

/// The values of one text. Their content is never read as a template.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Values(BTreeMap<&'static str, String>);

impl Values {
    #[must_use]
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.0.insert(name, value.into());
        self
    }

    /// A value that only opens or closes a section.
    #[must_use]
    pub fn flag(self, name: &'static str, on: bool) -> Self {
        self.with(name, if on { "yes" } else { "" })
    }

    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        self.0.keys().copied()
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Value,
    Open { inverted: bool },
    Close,
    Comment,
}

enum Piece<'a> {
    Text(&'a str),
    Tag { kind: Kind, name: &'a str, line: u32 },
}

fn pieces(text: &str) -> Result<Vec<Piece<'_>>, Problem> {
    let mut pieces = Vec::new();
    let mut at = 0;
    let mut line = 1;
    while let Some(open) = text[at..].find("{{").map(|found| at + found) {
        line += text[at..open].matches('\n').count() as u32;
        let unfinished = || Problem { line, kind: ProblemKind::Unfinished, name: String::new() };
        let close = open + 2 + text[open + 2..].find("}}").ok_or_else(unfinished)?;
        let inside = text[open + 2..close].trim();
        let (kind, name) = match inside.chars().next() {
            Some('#') => (Kind::Open { inverted: false }, inside[1..].trim()),
            Some('^') => (Kind::Open { inverted: true }, inside[1..].trim()),
            Some('/') => (Kind::Close, inside[1..].trim()),
            Some('!') => (Kind::Comment, ""),
            _ => (Kind::Value, inside),
        };
        let (mut from, mut to) = (open, close + 2);
        if kind != Kind::Value {
            let start = text[..open].rfind('\n').map_or(0, |newline| newline + 1);
            let end = text[to..].find('\n').map_or(text.len(), |newline| to + newline + 1);
            if text[start..open].trim().is_empty() && text[to..end].trim().is_empty() {
                (from, to) = (start, end);
            }
        }
        pieces.push(Piece::Text(&text[at..from]));
        pieces.push(Piece::Tag { kind, name, line });
        line += text[open..to].matches('\n').count() as u32;
        at = to;
    }
    pieces.push(Piece::Text(&text[at..]));
    Ok(pieces)
}

/// Reads a text without its values. The names that it uses are the answer.
pub fn check<'a>(text: &'a str, known: &[&str]) -> Result<Vec<&'a str>, Problem> {
    let mut open: Vec<(&str, u32)> = Vec::new();
    let mut used = Vec::new();
    for piece in pieces(text)? {
        let Piece::Tag { kind, name, line } = piece else { continue };
        let problem = |kind| Err(Problem { line, kind, name: name.to_owned() });
        match kind {
            Kind::Comment => continue,
            Kind::Close => {
                if open.pop().is_none_or(|(opened, _)| opened != name) {
                    return problem(ProblemKind::NotOpen);
                }
                continue;
            }
            Kind::Open { .. } => open.push((name, line)),
            Kind::Value => {}
        }
        if !known.contains(&name) {
            return problem(ProblemKind::Unknown);
        }
        if !used.contains(&name) {
            used.push(name);
        }
    }
    match open.pop() {
        Some((name, line)) => Err(Problem { line, kind: ProblemKind::NotClosed, name: name.to_owned() }),
        None => Ok(used),
    }
}

/// Puts the values in the text. The result has no empty line at its ends.
pub fn render(text: &str, values: &Values) -> Result<String, Problem> {
    let names: Vec<&str> = values.names().collect();
    check(text, &names)?;
    let mut out = String::with_capacity(text.len());
    // One entry for each open section: `true` if its text shows.
    let mut shown = vec![true];
    for piece in pieces(text)? {
        let visible = shown.last().copied().unwrap_or(true);
        match piece {
            Piece::Text(text) if visible => out.push_str(text),
            Piece::Tag { kind: Kind::Open { inverted }, name, .. } => {
                let empty = values.get(name).is_none_or(|value| value.trim().is_empty());
                shown.push(visible && empty == inverted);
            }
            Piece::Tag { kind: Kind::Close, .. } => drop(shown.pop()),
            Piece::Tag { kind: Kind::Value, name, .. } if visible => {
                out.push_str(values.get(name).unwrap_or_default().trim_matches('\n'));
            }
            Piece::Text(_) | Piece::Tag { .. } => {}
        }
    }
    Ok(match out.trim_matches('\n') {
        same if same.len() == out.len() => Cow::Owned(out),
        trimmed => Cow::Borrowed(trimmed),
    }
    .into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> Values {
        Values::default().with("name", "wren").with("none", "").flag("on", true)
    }

    fn shown(text: &str) -> String {
        render(text, &values()).unwrap()
    }

    #[test]
    fn a_value_takes_the_place_of_its_name() {
        assert_eq!(shown("Hello {{name}}, {{ name }}."), "Hello wren, wren.");
        assert_eq!(shown("no tag { } {a}"), "no tag { } {a}");
        assert_eq!(shown(""), "");
    }

    #[test]
    fn a_section_shows_only_with_its_value() {
        assert_eq!(shown("a{{#on}}b{{/on}}{{^on}}c{{/on}}d"), "abd");
        assert_eq!(shown("a{{#none}}b{{/none}}{{^none}}c{{/none}}"), "ac");
        assert_eq!(
            shown("{{#on}}x{{#none}}y{{^none}}z{{/none}}{{/none}}{{/on}}"),
            "x",
            "a hidden section hides its sections"
        );
    }

    #[test]
    fn a_tag_alone_on_its_line_leaves_no_line() {
        assert_eq!(shown("a\n{{#on}}\nb\n{{/on}}\nc"), "a\nb\nc");
        assert_eq!(shown("a\n  {{#none}}  \nb\n{{/none}}\nc"), "a\nc");
        assert_eq!(shown("a\n{{! a note\nof two lines }}\nc"), "a\nc");
        assert_eq!(shown("a\n{{name}}\nb"), "a\nwren\nb");
        assert_eq!(shown("a\n{{#on}}{{/on}}\nb"), "a\n\nb");
    }

    #[test]
    fn a_value_is_never_a_template() {
        let values = Values::default().with("text", "{{secret}} {{#x}}");
        assert_eq!(render("<{{text}}>", &values).unwrap(), "<{{secret}} {{#x}}>");
    }

    #[test]
    fn a_problem_has_its_line() {
        let problem = |text: &str| render(text, &values()).unwrap_err();
        let expected = |line, kind, name: &str| Problem { line, kind, name: name.into() };
        assert_eq!(problem("a\nb {{nam}}"), expected(2, ProblemKind::Unknown, "nam"));
        assert_eq!(problem("{{#on}}\n\n{{#name}}\n{{/on}}"), expected(4, ProblemKind::NotOpen, "on"));
        assert_eq!(problem("a\n{{#on}}\nb\n"), expected(2, ProblemKind::NotClosed, "on"));
        assert_eq!(problem("a\n\n{{name"), expected(3, ProblemKind::Unfinished, ""));
        assert_eq!(problem("{{/on}}").to_string(), "line 1: the section `on` ends but does not start");
    }

    #[test]
    fn the_names_that_a_text_uses_are_known() {
        assert_eq!(check("{{a}} {{#b}}{{a}}{{/b}} {{! c }}", &["a", "b", "c"]).unwrap(), ["a", "b"]);
    }
}
