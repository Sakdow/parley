//! A command that failed: its output opens by itself at its end, with the exit code and a way to give it to Claude.

use super::ThreadView;
use crate::client::Ask as _;
use protocol::{Blob, Query, Reply, Step, StepId, ToolState, ToolStep, ToolVerb};
use ui::prelude::*;

/// The last lines of an output that go into the message box.
const QUOTED_LINES: usize = 60;

impl ThreadView {
    pub(super) fn failed_output(
        &mut self,
        index: usize,
        step: &Step,
        tool: &ToolStep,
        blob: &Blob,
        cx: &mut Context<Self>,
    ) -> OutputBlock {
        let text = self.whole_output(index, &step.id, blob, cx);
        let (_, output) = exit_code(&text);
        let quoted = quote(&tool.target, output);
        let composer = self.composer.clone();
        let join = Button::new(("join-output", step.index as usize), "Joindre à la saisie")
            .small()
            .quiet()
            .on_click(move |_, window, cx| composer.update(cx, |composer, cx| composer.quote(&quoted, window, cx)));
        let copy = CopyButton::new(("copy-output", step.index as usize), output.to_string(), "Copier la sortie");
        self.output(index, step.id.clone(), output.to_string(), cx)
            .tail()
            .actions([join.into_any_element(), copy.into_any_element()])
    }

    /// The head of a long output stops at its first kilobytes, and the error of a command is at its end. So the
    /// thread reads the whole text one time.
    fn whole_output(&mut self, index: usize, id: &StepId, blob: &Blob, cx: &mut Context<Self>) -> String {
        let Some(hash) = blob.hash.clone() else { return blob.head.clone() };
        if let Some(text) = self.outputs.get(id) {
            return text.clone().unwrap_or_else(|| blob.head.clone());
        }
        self.outputs.insert(id.clone(), None);
        let answer = cx.ask(Query::Blob { hash });
        let id = id.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(Reply::Text(text)) = answer.await {
                let _ = this.update(cx, |this, cx| {
                    this.outputs.insert(id, Some(text));
                    this.resize(index, cx);
                });
            }
        })
        .detach();
        blob.head.clone()
    }
}

/// A command that failed shows its output without a click.
pub(super) fn opens_alone(tool: &ToolStep) -> bool {
    tool.verb == ToolVerb::Run && tool.state == ToolState::Failed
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
fn quote(command: &str, output: &str) -> String {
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
