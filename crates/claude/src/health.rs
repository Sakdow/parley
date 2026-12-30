use protocol::ClaudeHealth;
use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

/// The oldest version this crate was tested with.
pub const MIN_VERSION: &str = "2.1.348";

const VERSION_WAIT: Duration = Duration::from_secs(5);

/// Looks for the program and asks its version. With `chosen`, looks at this path only.
///
/// A desktop program does not get the `PATH` of the shell, so the usual folders come after it.
#[tracing::instrument(skip_all, fields(path, version))]
pub async fn find_binary(chosen: Option<&Path>) -> ClaudeHealth {
    let found = match chosen {
        Some(path) => Some(path.to_owned()).filter(|path| is_program(path)),
        None => {
            let home = env::home_dir().unwrap_or_default();
            candidates(env::var_os("PATH").as_deref(), &home).into_iter().find(|path| is_program(path))
        }
    };
    let version = match &found {
        Some(path) => version_of(path).await,
        None => None,
    };
    let span = tracing::Span::current();
    span.record("path", found.as_deref().map(tracing::field::debug));
    span.record("version", &version);
    ClaudeHealth {
        ok: version.as_deref().is_some_and(is_recent),
        path: found.or_else(|| chosen.map(Path::to_owned)),
        version,
        wanted: MIN_VERSION.to_owned(),
        ..ClaudeHealth::default()
    }
}

fn candidates(path: Option<&OsStr>, home: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> =
        path.map(|path| env::split_paths(path).filter(|dir| dir.is_absolute()).collect()).unwrap_or_default();
    let usual = [".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin", ".volta/bin"];
    folders.extend(usual.map(|dir| home.join(dir)));
    folders.extend(["/usr/local/bin", "/opt/homebrew/bin", "/usr/bin"].map(PathBuf::from));
    if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        let mut versions: Vec<_> = versions.flatten().collect();
        versions.sort_by_key(|entry| std::cmp::Reverse(numbers(&entry.file_name().to_string_lossy())));
        folders.extend(versions.iter().map(|entry| entry.path().join("bin")));
    }
    folders.into_iter().map(|dir| dir.join("claude")).collect()
}

fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
}

async fn version_of(path: &Path) -> Option<String> {
    let mut command = tokio::process::Command::new(path);
    command.arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    let output = tokio::time::timeout(VERSION_WAIT, command.output()).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let version = text.split_whitespace().next().filter(|word| word.starts_with(|c: char| c.is_ascii_digit()))?;
    Some(version.to_owned())
}

fn is_recent(version: &str) -> bool {
    numbers(version) >= numbers(MIN_VERSION)
}

fn numbers(version: &str) -> Vec<u64> {
    let digits = version.split(|c: char| !c.is_ascii_digit()).filter(|part| !part.is_empty());
    digits.map(|part| part.parse().unwrap_or(u64::MAX)).take(3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::ErrorKind::ExecutableFileBusy as Busy, os::unix::fs::PermissionsExt};

    fn program(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join("claude");
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        // A process that another test starts can hold the file open for writing until its own exec.
        let busy = |path: &Path| std::process::Command::new(path).output().is_err_and(|e| e.kind() == Busy);
        while busy(&path) {}
        path
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(is_recent(MIN_VERSION) && is_recent("2.1.1000") && is_recent("2.2.0") && is_recent("3.0.0"));
        assert!(!is_recent("2.1.99") && !is_recent("1.9.999") && !is_recent(""));
    }

    #[test]
    fn the_path_of_the_shell_comes_first_then_the_usual_folders() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".nvm/versions/node/v9.0.0")).unwrap();
        fs::create_dir_all(home.path().join(".nvm/versions/node/v22.1.0")).unwrap();
        let found = candidates(Some(OsStr::new("/x:relative:/y")), home.path());
        assert_eq!(found[0], Path::new("/x/claude"));
        assert_eq!(found[1], Path::new("/y/claude"));
        assert_eq!(found[2], home.path().join(".local/bin/claude"));
        assert_eq!(found[3], home.path().join(".claude/local/claude"));
        let at = |name: &str| found.iter().position(|path| path.to_string_lossy().contains(name)).unwrap();
        assert!(at("v22.1.0") < at("v9.0.0"));
        assert_eq!(candidates(None, home.path())[0], home.path().join(".local/bin/claude"));
    }

    #[tokio::test]
    async fn a_chosen_path_is_the_only_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = program(dir.path(), "echo '9.0.1 (Claude Code)'");
        let health = find_binary(Some(&path)).await;
        assert_eq!((health.ok, health.version.as_deref()), (true, Some("9.0.1")));
        assert_eq!(health.path.as_deref(), Some(path.as_path()));
        assert_eq!(health.wanted, MIN_VERSION);

        let missing = find_binary(Some(&dir.path().join("nothing"))).await;
        assert!(!missing.ok && missing.version.is_none() && missing.path.is_some());
    }

    #[tokio::test]
    async fn an_old_or_broken_program_is_not_ok() {
        let dir = tempfile::tempdir().unwrap();
        let old = find_binary(Some(&program(dir.path(), "echo '1.0.3 (Claude Code)'"))).await;
        assert_eq!((old.ok, old.version.as_deref()), (false, Some("1.0.3")));
        let broken = find_binary(Some(&program(dir.path(), "echo oops; exit 1"))).await;
        assert_eq!((broken.ok, broken.version), (false, None));
    }
}
