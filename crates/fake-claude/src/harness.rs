//! What a test needs to run the program.

use crate::{LOG_VAR, SCENARIO_VAR, Scenario};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};
use tempfile::TempDir;

/// A scenario on the disk, a folder to work in, and the record of what the program received.
pub struct Fake {
    dir: TempDir,
}

impl Fake {
    /// Panics if the temporary folder is not writable.
    pub fn new(scenario: &Scenario) -> Self {
        let written = (|| {
            let dir = tempfile::tempdir()?;
            fs::create_dir(dir.path().join("work"))?;
            fs::write(dir.path().join("scenario.json"), serde_json::to_vec(scenario)?)?;
            std::io::Result::Ok(dir)
        })();
        match written {
            Ok(dir) => Self { dir },
            Err(error) => panic!("The scenario is not writable in {}: {error}", std::env::temp_dir().display()),
        }
    }

    /// An empty folder for the session.
    pub fn cwd(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    /// The variables to start [`bin_path`] with.
    pub fn env(&self) -> Vec<(String, String)> {
        let path = |name: &str| self.dir.path().join(name).to_string_lossy().into_owned();
        vec![(SCENARIO_VAR.to_owned(), path("scenario.json")), (LOG_VAR.to_owned(), path("log.jsonl"))]
    }

    /// The flags of each start.
    pub fn starts(&self) -> Vec<Vec<String>> {
        let flags = |entry: Value| serde_json::from_value(entry.get("args")?.clone()).ok();
        self.log().into_iter().filter_map(flags).collect()
    }

    /// The process of each start.
    pub fn pids(&self) -> Vec<u64> {
        self.log().iter().filter_map(|entry| entry.get("pid")?.as_u64()).collect()
    }

    /// The messages that the program read, from all its starts.
    pub fn received(&self) -> Vec<Value> {
        let is_message = |entry: &Value| ["args", "server", "answer"].iter().all(|key| entry.get(key).is_none());
        self.log().into_iter().filter(is_message).collect()
    }

    /// The texts that a tool of an MCP server answered, from the oldest.
    pub fn answers(&self, tool: &str) -> Vec<String> {
        let of_tool = self.log().into_iter().filter(|entry| entry["tool"] == tool && entry.get("answer").is_some());
        of_tool.filter_map(|entry| entry["answer"][0]["text"].as_str().map(str::to_owned)).collect()
    }

    /// The tools of the MCP servers, as each start saw them.
    pub fn tools(&self) -> Vec<Value> {
        let tools = |mut entry: Value| serde_json::from_value::<Vec<Value>>(entry.get_mut("tools")?.take()).ok();
        self.log().into_iter().filter(|entry| entry.get("server").is_some()).filter_map(tools).flatten().collect()
    }

    fn log(&self) -> Vec<Value> {
        let text = fs::read_to_string(self.dir.path().join("log.jsonl")).unwrap_or_default();
        text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
    }
}

/// The program, compiled next to the running one. Cargo does not compile the binary of a dependency, so this function
/// does it when the binary is missing or older than its source.
///
/// Panics if the program does not compile.
pub fn bin_path() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let profile = std::env::current_exe().ok().and_then(|exe| profile_dir(&exe));
        let Some(profile) = profile else { panic!("The folder of the running program is unknown. Run it with cargo.") };
        let bin = profile.join("fake-claude");
        let built = if is_fresh(&bin) { String::new() } else { build(&profile) };
        assert!(bin.is_file(), "{} does not exist. {built}", bin.display());
        bin
    })
    .clone()
}

/// `target/debug`, from the path of a test, of an example or of a program. The folder of a test depends on the version of
/// cargo.
fn profile_dir(exe: &Path) -> Option<PathBuf> {
    let inner = |dir: &&Path| ["deps", "examples", "build"].iter().any(|name| dir.ends_with(name));
    exe.ancestors().skip(1).find(inner).or(Some(exe))?.parent().map(Path::to_owned)
}

/// Cargo waits while another command compiles, so a test calls it only for a change.
fn is_fresh(bin: &Path) -> bool {
    let changed = |path: &Path| fs::metadata(path).and_then(|data| data.modified()).ok();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources = fs::read_dir(root.join("src")).into_iter().flatten().flatten().map(|entry| entry.path());
    let last = sources.chain([root.join("Cargo.toml")]).filter_map(|path| changed(&path)).max();
    matches!((changed(bin), last), (Some(built), Some(last)) if built > last)
}

/// Returns what cargo says. An old binary still serves if cargo is not there.
fn build(profile: &Path) -> String {
    let name = profile.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if name == "debug" { "dev" } else { &name };
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.args(["build", "--quiet", "--bin", "fake-claude", "--profile", name]);
    command.arg("--manifest-path").arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    if let Some(target) = profile.parent() {
        command.arg("--target-dir").arg(target);
    }
    match command.output() {
        Ok(output) => String::from_utf8_lossy(&output.stderr).into_owned(),
        Err(error) => format!("Cargo did not start: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_next_to_the_test() {
        let dir = |exe: &str| profile_dir(Path::new(exe)).unwrap();
        assert_eq!(dir("/t/debug/deps/a-1"), Path::new("/t/debug"));
        assert_eq!(dir("/t/debug/build/a/1234/out/a-1"), Path::new("/t/debug"));
        assert_eq!(dir("/t/release/app"), Path::new("/t/release"));
    }
}
