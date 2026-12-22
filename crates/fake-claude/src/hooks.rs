//! The hooks of `--settings`.

use serde_json::{Map, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

/// Runs the hooks of `event`, one after the other, and gives the answers that they print in JSON. `subject` is the name
/// of the tool, or what the event matches on.
pub(crate) fn run(hooks: &Map<String, Value>, event: &str, subject: &str, input: &Value) -> Vec<Value> {
    let groups = hooks.get(event).and_then(Value::as_array).into_iter().flatten();
    let groups = groups.filter(|group| matches(group["matcher"].as_str().unwrap_or_default(), subject));
    let commands = groups.flat_map(|group| group["hooks"].as_array().into_iter().flatten());
    commands.filter_map(|hook| hook["command"].as_str()).filter_map(|command| one(command, input)).collect()
}

fn matches(matcher: &str, subject: &str) -> bool {
    matcher.is_empty()
        || matcher == "*"
        || matcher
            .split('|')
            .any(|one| one.strip_suffix(".*").map_or(one == subject, |start| subject.starts_with(start)))
}

fn one(command: &str, input: &Value) -> Option<Value> {
    let child = Command::new("sh").args(["-c", command]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn();
    let mut child = child.ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        // A hook can end without reading its input.
        let _ = writeln!(stdin, "{input}");
    }
    let output = child.wait_with_output().ok()?;
    serde_json::from_slice(&output.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matcher_names_one_tool_or_a_family() {
        assert!(matches("", "Read") && matches("*", "Read") && matches("Edit|Write", "Write"));
        assert!(matches("mcp__app__.*", "mcp__app__show") && !matches("Edit", "MultiEdit"));
    }
}
