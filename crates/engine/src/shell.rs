//! The `PATH` of the shell of the user. A desktop starts its programs with a short one, so `claude`, `node` or `gopls`
//! can be missing from it.

use std::{
    ffi::OsStr,
    io::{BufRead as _, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

const MARK: &str = "__app_path__=";
const LIMIT: Duration = Duration::from_secs(4);
const FILE: &str = "path.txt";

/// The `PATH` for all the programs that the engine starts. A shell can take a second to start, so the engine uses the last
/// answer and asks again for the next start.
pub fn path(folder: &Path) -> Option<String> {
    let file = folder.join(FILE);
    let keep = |file: &Path| {
        let path = ask()?;
        let _ = std::fs::write(file, &path);
        Some(path)
    };
    match std::fs::read_to_string(&file) {
        Ok(path) if !path.is_empty() => {
            thread::spawn(move || keep(&file));
            Some(path)
        }
        _ => keep(&file),
    }
}

fn ask() -> Option<String> {
    ask_with(&std::env::var_os("SHELL")?)
}

fn ask_with(shell: &OsStr) -> Option<String> {
    let mut child = Command::new(shell)
        .args(["-lic", &format!("printf '\\n{MARK}%s\\n' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = BufReader::new(child.stdout.take()?);
    let (sender, path) = mpsc::channel();
    // A program that the files of the shell leave behind keeps the output open, so the end of the output can never come.
    thread::spawn(move || {
        let path = out.lines().map_while(Result::ok).find_map(|line| find(&line));
        let _ = sender.send(path);
    });
    let path = path.recv_timeout(LIMIT);
    let _ = child.kill();
    let _ = child.wait();
    path.ok()?
}

/// The files of the shell can print other lines.
fn find(line: &str) -> Option<String> {
    let path = line.strip_prefix(MARK)?.trim();
    (!path.is_empty()).then(|| path.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_marked_line_gives_the_path() {
        assert_eq!(find("__app_path__=/a:/b"), Some("/a:/b".into()));
        assert_eq!(find("Welcome"), None);
        assert_eq!(find("__app_path__="), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_left_behind_by_the_shell_does_not_delay_the_answer() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().expect("a folder");
        let shell = folder.path().join("shell");
        std::fs::write(&shell, "#!/bin/sh\nsleep 3 &\nshift\nPATH=/a:/b\neval \"$1\"\n").expect("a shell");
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).expect("a program");
        let start = std::time::Instant::now();
        assert_eq!(ask_with(shell.as_os_str()), Some("/a:/b".into()));
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
    }
}
