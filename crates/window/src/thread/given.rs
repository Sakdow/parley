//! What Claude gave to a tool: a command, a pattern, a file, or the lines that it changes.

use crate::words;
use protocol::{ToolState, ToolStep, ToolVerb};
use serde_json::Value;
use std::{path::Path, sync::Arc};
use ui::{code::LineKind, prelude::*};

/// A change of more lines shows its start. The file has the rest.
const MOST_LINES: usize = 400;
/// The lines around a change that do not change.
const AROUND: usize = 3;

pub(super) struct Given {
    pub input: SharedString,
    pub change: Option<Changed>,
}

pub(super) struct Changed {
    pub text: SharedString,
    pub kinds: Arc<[LineKind]>,
}

impl Given {
    pub(super) fn of(tool: &ToolStep) -> Self {
        let change = matches!(tool.verb, ToolVerb::Edit | ToolVerb::Write).then(|| changed(&tool.input)).flatten();
        Self { input: input(tool).into(), change }
    }

    /// The tool got nothing that the user can read.
    pub(super) fn is_nothing(tool: &ToolStep) -> bool {
        tool.target.is_empty() && tool.input.as_object().is_none_or(serde_json::Map::is_empty)
    }
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn input(tool: &ToolStep) -> String {
    let path = |path: &str| if path.starts_with('/') { words::path(Path::new(path)) } else { path.to_string() };
    match tool.verb {
        ToolVerb::Run => text(&tool.input, "command").unwrap_or(&tool.target).to_string(),
        ToolVerb::Read => {
            let number = |key: &str| tool.input.get(key).and_then(Value::as_u64);
            let lines = match (number("offset"), number("limit")) {
                (Some(from), Some(count)) => format!(", lines {from} to {}", from + count.max(1) - 1),
                (None, Some(count)) => format!(", {}", words::count(count as usize, "line")),
                (Some(from), None) => format!(", from line {from}"),
                (None, None) => String::new(),
            };
            path(&tool.target) + &lines
        }
        ToolVerb::Edit | ToolVerb::Write => path(&tool.target),
        ToolVerb::Search => {
            let pattern = text(&tool.input, "pattern").unwrap_or(&tool.target);
            let places = [text(&tool.input, "path").map(path), text(&tool.input, "glob").map(str::to_string)];
            places.into_iter().flatten().fold(pattern.to_string(), |all, place| format!("{all}\nin {place}"))
        }
        _ => fields(&tool.input).unwrap_or_else(|| tool.target.clone()),
    }
}

/// One line for each field. `None` when there is no field.
fn fields(input: &Value) -> Option<String> {
    let fields = input.as_object().filter(|fields| !fields.is_empty())?;
    let line = |(name, value): (&String, &Value)| match value {
        Value::String(text) => format!("{name}: {text}"),
        value => format!("{name}: {value}"),
    };
    Some(fields.iter().map(line).collect::<Vec<_>>().join("\n"))
}

/// The lines that an edit removes and adds, with some of the lines around them.
fn changed(input: &Value) -> Option<Changed> {
    let mut lines: Vec<(LineKind, &str)> = Vec::new();
    if let Some(content) = text(input, "content") {
        lines.extend(content.lines().map(|line| (LineKind::Added, line)));
    } else {
        let edits = match input.get("edits").and_then(Value::as_array) {
            Some(edits) => edits.iter().collect(),
            None => vec![input],
        };
        for edit in edits {
            if !lines.is_empty() {
                lines.push((LineKind::Same, "…"));
            }
            differ(text(edit, "old_string")?, text(edit, "new_string")?, &mut lines);
        }
    }
    if lines.is_empty() {
        return None;
    }
    let left = lines.len().saturating_sub(MOST_LINES);
    lines.truncate(MOST_LINES);
    let more = format!("… {left} more lines");
    if left > 0 {
        lines.push((LineKind::Same, &more));
    }
    let kinds = lines.iter().map(|(kind, _)| *kind).collect();
    // An empty line at the end has no place in the lines of a text.
    let text = lines.iter().map(|(_, line)| if line.is_empty() { " " } else { line }).collect::<Vec<_>>().join("\n");
    Some(Changed { text: text.into(), kinds })
}

fn differ<'a>(old: &'a str, new: &'a str, lines: &mut Vec<(LineKind, &'a str)>) {
    let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let tail = old.iter().skip(head).rev().zip(new.iter().skip(head).rev()).take_while(|(a, b)| a == b).count();
    let same = |line: &&'a str| (LineKind::Same, *line);
    lines.extend(new.iter().take(head).skip(head.saturating_sub(AROUND)).map(same));
    lines.extend(old.iter().take(old.len() - tail).skip(head).map(|line| (LineKind::Removed, *line)));
    lines.extend(new.iter().take(new.len() - tail).skip(head).map(|line| (LineKind::Added, *line)));
    lines.extend(new.iter().skip(new.len() - tail).take(AROUND).map(same));
}

/// What the tool gave back, in a few words for the end of its line. `None` when the line says it already, or when the
/// window has only the start of the output.
pub(crate) fn gave(tool: &ToolStep) -> Option<String> {
    let output = tool.output.as_ref().filter(|output| tool.state == ToolState::Done && output.hash.is_none())?;
    let lines = || output.head.lines().filter(|line| !line.trim().is_empty());
    match tool.verb {
        ToolVerb::Read => {
            // Claude Code puts the number of the line before each line.
            let is_numbered = |line: &&str| {
                let rest = line.trim_start().trim_start_matches(|letter: char| letter.is_ascii_digit());
                rest.len() < line.trim_start().len() && rest.starts_with(['→', '\t'])
            };
            Some(output.head.lines().filter(is_numbered).count())
                .filter(|count| *count > 0)
                .map(|count| words::count(count, "line"))
        }
        ToolVerb::Search => {
            let first = lines().next()?;
            if first.starts_with("No ") {
                return Some("nothing".into());
            }
            if let Some(found) = first.strip_prefix("Found ") {
                let mut parts = found.split_whitespace();
                let (count, what) = (parts.next()?.replace(',', "").parse().ok()?, parts.next()?);
                return Some(words::count(count, what.trim_end_matches('s')));
            }
            let what = if tool.name == "Glob" { "file" } else { "match" };
            let count = lines().count();
            Some(if what == "match" && count != 1 { format!("{count} matches") } else { words::count(count, what) })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::Blob;
    use serde_json::json;

    fn tool(verb: ToolVerb, target: &str, input: Value, output: &str) -> ToolStep {
        ToolStep {
            call: "call".into(),
            name: "Tool".into(),
            verb,
            target: target.into(),
            input,
            output: Some(Blob::inline(output)),
            state: ToolState::Done,
            ended_at: None,
            parent: None,
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        }
    }

    #[test]
    fn a_tool_says_what_it_got() {
        let input = |verb, target: &str, input| Given::of(&tool(verb, target, input, "")).input.to_string();
        assert_eq!(input(ToolVerb::Run, "ls", json!({ "command": "ls\npwd" })), "ls\npwd");
        let read = json!({ "offset": 41, "limit": 20 });
        assert_eq!(input(ToolVerb::Read, "src/a.rs", read), "src/a.rs, lines 41 to 60");
        assert_eq!(input(ToolVerb::Search, "hold", json!({ "pattern": "hold", "path": "src" })), "hold\nin src");
        assert_eq!(input(ToolVerb::Server, "x", json!({ "id": 4, "name": "Orbit" })), "id: 4\nname: Orbit");
        assert_eq!(input(ToolVerb::Skill, "tidy", Value::Null), "tidy");
    }

    #[test]
    fn an_edit_shows_its_lines_and_a_few_around_them() {
        let edit = json!({ "old_string": "a\nb\nc\nd\nold\n\nz", "new_string": "a\nb\nc\nd\nnew\n\nz" });
        let change = Given::of(&tool(ToolVerb::Edit, "a.rs", edit, "")).change.unwrap();
        assert_eq!(&*change.text, "b\nc\nd\nold\nnew\n \nz");
        let (same, gone, new) = (LineKind::Same, LineKind::Removed, LineKind::Added);
        assert_eq!(*change.kinds, [same, same, same, gone, new, same, same]);
        assert_eq!(change.text.lines().count(), change.kinds.len());
    }

    #[test]
    fn a_long_new_file_shows_its_start() {
        let content: String = (0..1_000).map(|at| format!("line {at}\n")).collect();
        let change = Given::of(&tool(ToolVerb::Write, "a.rs", json!({ "content": content }), "")).change.unwrap();
        assert_eq!(change.kinds.len(), MOST_LINES + 1);
        assert!(change.text.ends_with("… 600 more lines"));
    }

    #[test]
    fn a_line_ends_with_what_the_tool_gave() {
        let gives = |verb, output| gave(&tool(verb, "x", Value::Null, output));
        assert_eq!(gives(ToolVerb::Read, "     1→a\n     2→\n\n<note>"), Some("2 lines".into()));
        assert_eq!(gives(ToolVerb::Search, "Found 12 files\na\nb"), Some("12 files".into()));
        assert_eq!(gives(ToolVerb::Search, "a.rs:1:x\nb.rs:2:x"), Some("2 matches".into()));
        assert_eq!(gives(ToolVerb::Search, "No matches found"), Some("nothing".into()));
        assert_eq!(gives(ToolVerb::Run, "ok"), None);
        let cut = Blob { hash: Some("h".into()), ..Blob::inline("1→a") };
        assert_eq!(gave(&ToolStep { output: Some(cut), ..tool(ToolVerb::Read, "x", Value::Null, "") }), None);
    }
}
