use crate::{count, find};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ROOT: &str = "/sys/fs/cgroup";
/// A manager that does not answer must not stop the first message of the user.
const ANSWER: Duration = Duration::from_secs(2);
const STOP: Duration = Duration::from_secs(1);
/// The options of the newest systemd first. Without the first one, systemd replaces each `$` in the words of a command.
/// Without the second one, it ends Claude because one of its commands used too much memory.
const OPTIONS: [&[&str]; 3] =
    [&["--expand-environment=no", "--property=OOMPolicy=continue"], &["--property=OOMPolicy=continue"], &[]];
/// Prints its own word, then its group.
const TRY: [&str; 4] = ["sh", "-c", "echo \"$0\" && cat /proc/self/cgroup", WORD];
const WORD: &str = "$$HOME";

/// The manager of the units of the user. The groups of one engine are in one slice, which stays when they are gone.
pub struct Systemd {
    run: PathBuf,
    slice: String,
    /// The slice in the file system of the kernel.
    pub folder: PathBuf,
    options: &'static [&'static str],
}

impl Systemd {
    /// Makes an empty group, so the answer is about what really works.
    pub fn find(name: &str) -> Option<Self> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let slice = format!("{name}-{}.slice", std::process::id());
        let mut systemd = Self { run: find("systemd-run", None)?, slice, folder: PathBuf::new(), options: &[] };
        let group = OPTIONS.iter().enumerate().find_map(|(number, options)| {
            systemd.options = options;
            systemd.try_group(&format!("{name}-{}-try-{number}.scope", std::process::id()))
        })?;
        systemd.folder = Path::new(ROOT).join(Path::new(&group).parent()?.strip_prefix("/").ok()?);
        if !systemd.folder.join(count::EVENTS).exists() {
            return None;
        }
        systemd.sweep(name);
        Some(systemd)
    }

    /// The group of a program that starts with these options. `None` if it is not in the unit or if its words changed.
    fn try_group(&self, unit: &str) -> Option<String> {
        let prefix = self.prefix(unit, 64 << 20);
        let mut command = Command::new(&prefix[0]);
        command.args(&prefix[1..]).args(TRY);
        let text = output(command, ANSWER)?;
        let group = text.strip_prefix(WORD)?.lines().find_map(|line| line.strip_prefix("0::"))?.trim();
        group.ends_with(unit).then(|| group.to_owned())
    }

    pub fn prefix(&self, unit: &str, memory: u64) -> Vec<String> {
        let mut words: Vec<String> = vec![
            self.run.display().to_string(),
            "--user".into(),
            "--scope".into(),
            "--quiet".into(),
            "--collect".into(),
            "--no-ask-password".into(),
            format!("--slice={}", self.slice),
            format!("--unit={unit}"),
            format!("--property=MemoryMax={memory}"),
            // With a swap, a full group writes to the disk for many seconds before its end, and the computer waits.
            "--property=MemorySwapMax=0".into(),
        ];
        words.extend(self.options.iter().map(|&option| option.into()));
        words.push("--".into());
        words
    }

    pub fn stop(&self) {
        control(&["stop", &self.slice], STOP);
    }

    /// An engine that died left its slice, and perhaps programs that nobody owns.
    fn sweep(&self, name: &str) {
        let around = self.folder.parent().and_then(|folder| std::fs::read_dir(folder).ok());
        let names = around.into_iter().flatten().flatten().filter_map(|entry| entry.file_name().into_string().ok());
        let dead: Vec<String> = names.filter(|slice| owner(slice, name).is_some_and(|pid| !is_alive(pid))).collect();
        if !dead.is_empty() {
            let words: Vec<&str> = ["--no-block", "stop"].into_iter().chain(dead.iter().map(String::as_str)).collect();
            control(&words, STOP);
        }
    }
}

fn owner(slice: &str, name: &str) -> Option<u32> {
    slice.strip_prefix(name)?.strip_prefix('-')?.strip_suffix(".slice")?.parse().ok()
}

fn is_alive(pid: u32) -> bool {
    Path::new("/proc").join(pid.to_string()).exists()
}

fn control(words: &[&str], limit: Duration) {
    let mut command = Command::new("systemctl");
    command.arg("--user").args(words);
    if output(command, limit).is_none() {
        tracing::info!("systemd did not stop a slice");
    }
}

/// `None` if the program fails or takes too long. Its output must fit in a pipe.
fn output(mut command: Command, limit: Duration) -> Option<String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().ok()?;
    let start = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let output = child.wait_with_output().ok().filter(|output| output.status.success())?;
    String::from_utf8(output.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slice_gives_the_engine_that_made_it() {
        assert_eq!(owner("app-42.slice", "app"), Some(42));
        for other in ["app.slice", "app-x.slice", "application-42.slice", "app-42-claude.scope"] {
            assert_eq!(owner(other, "app"), None, "{other}");
        }
    }

    #[test]
    fn a_program_that_does_not_end_is_stopped() {
        let mut command = Command::new("sleep");
        command.arg("30");
        let start = Instant::now();
        assert_eq!(output(command, Duration::from_millis(50)), None);
        assert!(start.elapsed() < Duration::from_secs(5));
    }
}
