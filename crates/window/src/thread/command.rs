//! A command that failed: its output opens by itself at its end, with the exit code and a way to give it to Claude.

use protocol::{ToolState, ToolStep, ToolVerb};

/// The last lines of an output that go into the message box.
const QUOTED_LINES: usize = 60;

/// A command that failed shows its output without a click. One that the user stopped did not fail.
pub(super) fn opens_alone(tool: &ToolStep) -> bool {
    tool.verb == ToolVerb::Run && tool.state == ToolState::Failed && !tool.stopped
}

/// Claude Code starts the result of a command that fails with its exit code.
pub(super) fn exit_code(text: &str) -> (Option<i32>, &str) {
    let Some(rest) = text.strip_prefix("Exit code ") else { return (None, text) };
    let (code, output) = rest.split_once('\n').unwrap_or((rest, ""));
    match code.trim().parse() {
        Ok(code) => (Some(code), output),
        Err(_) => (None, text),
    }
}

/// The command and the end of its output, as a block of the message.
pub(super) fn quote(command: &str, output: &str) -> String {
    let lines: Vec<&str> = output.lines().collect();
    let tail = lines[lines.len().saturating_sub(QUOTED_LINES)..].join("\n");
    format!("```console\n$ {command}\n{tail}\n```\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exit_code_leaves_the_output() {
        assert_eq!(exit_code("Exit code 101\nerror: two\n"), (Some(101), "error: two\n"));
        assert_eq!(exit_code("all good"), (None, "all good"));
        assert_eq!(exit_code("Exit code later"), (None, "Exit code later"));
    }

    #[test]
    fn the_quote_keeps_the_end_of_a_long_output() {
        let output: String = (1..=100).map(|n| format!("line {n}\n")).collect();
        let quoted = quote("cargo test", &output);
        assert!(quoted.starts_with("```console\n$ cargo test\nline 41\n"));
        assert!(quoted.ends_with("line 100\n```\n"));
    }
}
