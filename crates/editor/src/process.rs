use crate::limits::MAX_MESSAGE_BYTES;
use anyhow::{Context, Result, bail};
use group::Group as Memory;
use rustix::process::{Pid, Signal, kill_process_group};
use std::{
    os::unix::process::ExitStatusExt as _,
    process::{ExitStatus, Stdio},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
};

/// The process group of a child. Its end kills the whole group, so no grandchild stays.
pub(crate) struct Group(Option<Pid>);

impl Group {
    pub fn of(child: &Child) -> Self {
        Self(child.id().and_then(|id| Pid::from_raw(id as i32)))
    }

    pub fn kill(&self) {
        if let Some(pid) = self.0 {
            let _ = kill_process_group(pid, Signal::KILL);
        }
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.kill();
    }
}

/// What to say if the memory ended the program. Nobody in the app sent a signal to it.
pub(crate) fn memory_stop(group: Option<&Memory>, status: ExitStatus) -> Option<String> {
    Some(group?.ended(status.signal() == Some(Signal::KILL.as_raw()))?.to_string())
}

pub(crate) struct Output {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// The last lines of the errors, or of the normal output if there is no error text.
    pub fn complaint(&self) -> String {
        let text = if self.stderr.trim().is_empty() { &self.stdout } else { &self.stderr };
        tail(text.trim(), 2000).to_owned()
    }
}

/// Runs a short program to its end. The program gets `input` and dies if the future is dropped.
pub(crate) async fn run(mut command: Command, input: Option<&str>, limit: Duration) -> Result<Output> {
    let name = command.as_std().get_program().to_string_lossy().into_owned();
    command.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().with_context(|| format!("`{name}` did not start. Check that it is installed."))?;
    let group = Group::of(&child);
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let feed = async {
        if let (Some(mut stdin), Some(input)) = (stdin, input) {
            let _ = stdin.write_all(input.as_bytes()).await;
        }
    };
    let work = async {
        let (_, stdout, stderr, status) = tokio::join!(feed, read_all(stdout), read_all(stderr), child.wait());
        Ok(Output { code: status?.code(), stdout: stdout?, stderr: stderr? })
    };
    let Ok(output) = tokio::time::timeout(limit, work).await else {
        drop(group);
        bail!("`{name}` did not finish in {} s and the app stopped it. Run it by hand to see why.", limit.as_secs());
    };
    output
}

async fn read_all(source: Option<impl AsyncRead + Unpin>) -> Result<String> {
    let mut bytes = Vec::new();
    if let Some(source) = source {
        source.take(MAX_MESSAGE_BYTES as u64).read_to_end(&mut bytes).await?;
    }
    Ok(String::from_utf8(bytes).unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned()))
}

/// The end of `text`, at most `max` bytes, from the start of a character.
pub(crate) fn tail(text: &str, max: usize) -> &str {
    let mut start = text.len().saturating_sub(max);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

/// Adds `text` without the escape codes of a terminal and keeps the last `max` bytes.
pub(crate) fn append_plain(output: &mut String, text: &str, max: usize) {
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => skip_escape(&mut chars),
            '\r' => {}
            _ => output.push(c),
        }
    }
    if output.len() > max + max / 4 {
        *output = tail(output, max).to_owned();
    }
}

fn skip_escape(chars: &mut std::str::Chars<'_>) {
    match chars.next() {
        Some('[') => {
            chars.find(|c| ('@'..='~').contains(c));
        }
        Some(']') => {
            let mut last = ' ';
            for c in chars {
                if c == '\u{7}' || (last == '\u{1b}' && c == '\\') {
                    break;
                }
                last = c;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn shell(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]).process_group(0).kill_on_drop(true);
        command
    }

    #[tokio::test]
    async fn feeds_a_long_input_without_a_deadlock() {
        let input = "line\n".repeat(200_000);
        let output = run(shell("cat"), Some(&input), Duration::from_secs(10)).await.unwrap();
        assert!(output.ok() && output.stdout == input);
    }

    #[tokio::test]
    async fn a_program_that_does_not_read_its_input_is_fine() {
        let output = run(shell("exit 3"), Some(&"x".repeat(1_000_000)), Duration::from_secs(10)).await.unwrap();
        assert_eq!(output.code, Some(3));
    }

    #[tokio::test]
    async fn a_timeout_kills_the_grandchildren() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("late");
        let script = format!("(sleep 1; touch {}) & wait", file.display());
        let error = run(shell(&script), None, Duration::from_millis(100)).await.err().unwrap();
        assert!(error.to_string().contains("did not finish"));
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!file.exists());
    }

    #[test]
    fn plain_output_has_no_escape_code() {
        let mut output = String::new();
        append_plain(&mut output, "\u{1b}[31mred\u{1b}[0m\r\n\u{1b}]8;;http://a\u{7}link\u{1b}]8;;\u{1b}\\!", 100);
        assert_eq!(output, "red\nlink!");
    }

    #[test]
    fn long_output_keeps_its_end() {
        let mut output = "é".repeat(100);
        append_plain(&mut output, "end", 21);
        assert!(output.ends_with("éend") && output.len() <= 21);
    }
}
