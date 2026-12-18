use crate::{
    Git, Repo,
    error::{Error, Result, clean_output},
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
    thread,
};

/// What a user can have in a configuration and that changes the output or the effect of a command of the app.
const PLAIN_CONFIG: &[&str] = &[
    "core.quotepath=off",
    "core.hooksPath=/dev/null",
    "core.safecrlf=false",
    "color.ui=false",
    "submodule.recurse=false",
    "diff.suppressBlankEmpty=false",
    "diff.autoRefreshIndex=true",
    "diff.orderFile=/dev/null",
    "log.showSignature=false",
    "merge.conflictStyle=merge",
    "i18n.commitEncoding=utf-8",
    "i18n.logOutputEncoding=utf-8",
    "checkout.workers=0",
];

/// An engine that starts from a hook or from a terminal of an editor inherits these.
const INHERITED: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
    "GIT_NAMESPACE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_EXTERNAL_DIFF",
    "GIT_DIFF_OPTS",
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
    "GIT_EDITOR",
    "GIT_SEQUENCE_EDITOR",
    "LANGUAGE",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Read,
    Write,
    Hooked,
}

pub(crate) struct Output {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// One run of `git`.
#[must_use]
pub(crate) struct Call<'a> {
    git: &'a Git,
    dir: &'a Path,
    kind: Kind,
    name: &'static str,
    config: Vec<String>,
    args: Vec<OsString>,
    env: Vec<(&'static str, OsString)>,
    input: Option<Vec<u8>>,
    literal_paths: bool,
}

impl Git {
    pub(crate) fn read<'a>(&'a self, dir: &'a Path, name: &'static str) -> Call<'a> {
        Call::new(self, dir, Kind::Read, name)
    }

    pub(crate) fn write<'a>(&'a self, dir: &'a Path, name: &'static str) -> Call<'a> {
        Call::new(self, dir, Kind::Write, name)
    }
}

impl Repo {
    /// Takes no lock, so it never makes a command of the user fail.
    pub(crate) fn read(&self, name: &'static str) -> Call<'_> {
        self.git.read(&self.root, name)
    }

    /// The hooks of the user do not run.
    pub(crate) fn write(&self, name: &'static str) -> Call<'_> {
        self.git.write(&self.root, name)
    }

    /// The hooks of the user run, and they see the environment of a normal terminal.
    pub(crate) fn hooked(&self, name: &'static str) -> Call<'_> {
        Call::new(&self.git, &self.root, Kind::Hooked, name)
    }
}

impl<'a> Call<'a> {
    fn new(git: &'a Git, dir: &'a Path, kind: Kind, name: &'static str) -> Self {
        Self {
            git,
            dir,
            kind,
            name,
            config: Vec::new(),
            args: Vec::new(),
            env: Vec::new(),
            input: None,
            literal_paths: true,
        }
    }

    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    pub fn args<T: Into<OsString>>(mut self, args: impl IntoIterator<Item = T>) -> Self {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    pub fn config(mut self, value: impl Into<String>) -> Self {
        self.config.push(value.into());
        self
    }

    pub fn env(mut self, key: &'static str, value: impl Into<OsString>) -> Self {
        self.env.push((key, value.into()));
        self
    }

    /// For a command that refuses `--literal-pathspecs`.
    pub fn pathspecs(mut self) -> Self {
        self.literal_paths = false;
        self
    }

    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self
    }

    fn command(&self) -> Command {
        let mut command = Command::new("git");
        for name in INHERITED {
            command.env_remove(name);
        }
        command.envs(self.git.env.iter().map(|(key, value)| (key, value)));
        command.current_dir(self.dir).arg("--no-pager");
        match self.kind {
            Kind::Read | Kind::Write => {
                command.args(self.literal_paths.then_some("--literal-pathspecs")).env("LC_ALL", "C");
                for value in PLAIN_CONFIG {
                    command.args(["-c", value]);
                }
            }
            Kind::Hooked => {
                // A hook that reads files as UTF-8 fails under `LC_ALL=C`, so only the messages change.
                if let Some(locale) = self.var("LC_ALL") {
                    command.env_remove("LC_ALL").env("LANG", locale);
                }
                command.env("LC_MESSAGES", "C");
            }
        }
        if self.kind == Kind::Read {
            command.env("GIT_OPTIONAL_LOCKS", "0");
        }
        for value in &self.config {
            command.args(["-c", value]);
        }
        command
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ASKPASS", "")
            .env("GCM_INTERACTIVE", "never")
            .env("GIT_PAGER", "cat")
            .env("GIT_EDITOR", "true")
            .arg(self.name)
            .args(&self.args)
            .envs(self.env.iter().map(|(key, value)| (key, value)))
            .stdin(if self.input.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// The value that `git` gets if this call does not set it.
    pub fn var(&self, name: &str) -> Option<OsString> {
        let own = self.git.env.iter().rev().find(|(key, _)| key == name).map(|(_, value)| value.clone());
        own.or_else(|| std::env::var_os(name)).filter(|value| !value.is_empty())
    }

    fn spawn(&self) -> Result<Child> {
        self.start(&mut self.command())
    }

    fn start(&self, command: &mut Command) -> Result<Child> {
        command.spawn().map_err(|source| match source.kind() {
            io::ErrorKind::NotFound if self.dir.is_dir() => Error::NoGit,
            io::ErrorKind::NotFound => Error::NotRepo { path: self.dir.into() },
            _ => Error::io(format!("run `git {}`", self.name))(source),
        })
    }

    /// Starts a program that reads its input until the caller closes it. The errors go nowhere.
    pub fn open(self) -> Result<Child> {
        self.start(self.command().stdin(Stdio::piped()).stderr(Stdio::null()))
    }

    fn io_error(&self) -> impl FnOnce(io::Error) -> Error {
        Error::io(format!("read the output of `git {}`", self.name))
    }

    pub fn failed(&self, output: &Output) -> Error {
        Error::Failed { command: self.name, output: clean_output(&[&output.stderr, &output.stdout]) }
    }

    /// Any exit code is a result here.
    pub fn run(&mut self) -> Result<Output> {
        let child = self.spawn()?;
        let output = self.feed(child, Child::wait_with_output)?;
        Ok(Output { code: output.status.code(), stdout: output.stdout, stderr: output.stderr })
    }

    /// Writes the output in files of `folder`. A program that a hook leaves behind keeps a pipe open, and then the end
    /// of `git` is not the end of the output.
    pub fn run_to_files(&mut self, folder: &Path) -> Result<Output> {
        let path = |name: &str| folder.join(name);
        let create = |name: &str| File::create(path(name)).map_err(Error::io("make a temporary file"));
        let child = self.start(self.command().stdout(create("stdout")?).stderr(create("stderr")?))?;
        let status = self.feed(child, |mut child| child.wait())?;
        let read = |name: &str| fs::read(path(name)).map_err(self.io_error());
        Ok(Output { code: status.code(), stdout: read("stdout")?, stderr: read("stderr")? })
    }

    fn feed<T>(&mut self, mut child: Child, wait: impl FnOnce(Child) -> io::Result<T>) -> Result<T> {
        let pipe = child.stdin.take().zip(self.input.take());
        thread::scope(|scope| {
            if let Some((mut stdin, input)) = pipe {
                // A command that ends early closes the pipe. Its exit code says why.
                scope.spawn(move || stdin.write_all(&input).ok());
            }
            wait(child)
        })
        .map_err(self.io_error())
    }

    /// Exit code 0 is `true` and 1 is `false`.
    pub fn check(mut self) -> Result<bool> {
        let output = self.run()?;
        match output.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(self.failed(&output)),
        }
    }

    pub fn bytes(mut self) -> Result<Vec<u8>> {
        let output = self.run()?;
        if output.code == Some(0) { Ok(output.stdout) } else { Err(self.failed(&output)) }
    }

    pub fn text(self) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.bytes()?).trim_end_matches('\n').to_string())
    }

    pub fn done(self) -> Result<()> {
        self.bytes().map(drop)
    }

    /// Reads a large output while it arrives. If `read` stops before the end, the program stops too.
    pub fn stream<T>(self, read: impl FnOnce(&mut BufReader<ChildStdout>) -> io::Result<T>) -> Result<T> {
        let mut child = self.spawn()?;
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let mut stopped = false;
        let (value, errors) = thread::scope(|scope| {
            let errors = scope.spawn(move || {
                let mut text = Vec::new();
                if let Some(mut stderr) = stderr {
                    stderr.read_to_end(&mut text).ok();
                }
                text
            });
            let value = match stdout {
                Some(stdout) => {
                    let mut reader = BufReader::with_capacity(128 * 1024, stdout);
                    read(&mut reader).and_then(|value| {
                        stopped = reader.read(&mut [0])? > 0;
                        Ok(value)
                    })
                }
                None => Err(io::Error::other("no output")),
            };
            if stopped || value.is_err() {
                child.kill().ok();
            }
            (value, errors.join().unwrap_or_default())
        });
        let status = child.wait().map_err(self.io_error())?;
        let value = value.map_err(self.io_error())?;
        if status.success() || stopped {
            Ok(value)
        } else {
            Err(self.failed(&Output { code: status.code(), stdout: Vec::new(), stderr: errors }))
        }
    }
}

/// The items of a NUL-separated output.
pub(crate) fn items(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output.split(|byte| *byte == 0).filter(|item| !item.is_empty())
}

pub(crate) fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A revision goes on the command line, so it must not look like an option.
pub(crate) fn check_rev(rev: &str) -> Result<&str> {
    let bad = rev.is_empty() || rev.starts_with('-') || rev.contains(|c: char| c.is_control());
    if bad { Err(Error::InvalidRev { rev: rev.into() }) } else { Ok(rev) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn a_revision_cannot_be_an_option() {
        assert!(check_rev("--output=/tmp/x").is_err());
        assert!(check_rev("").is_err());
        assert!(check_rev("a\nb").is_err());
        assert!(check_rev("refs/heads/a-b").is_ok());
        assert!(check_rev("HEAD~1").is_ok());
    }

    #[test]
    fn a_missing_folder_is_not_a_missing_program() {
        let error = Git::new().read(Path::new("/no/such/folder"), "status").done().unwrap_err();
        assert!(matches!(error, Error::NotRepo { .. }), "{error}");
        let error = Git::with_env([("PATH", "/no/such/folder")]).read(Path::new("/"), "status").done().unwrap_err();
        assert!(matches!(error, Error::NoGit), "{error}");
    }

    #[test]
    fn a_hook_keeps_the_encoding_of_the_user_and_the_paths_of_a_terminal() {
        let git = Git::with_env([("LC_ALL", "fr_FR.UTF-8")]);
        let set = |kind| -> Vec<(String, Option<String>)> {
            let text = |value: &OsStr| value.to_string_lossy().into_owned();
            let command = Call::new(&git, Path::new("/"), kind, "x").command();
            command.get_envs().map(|(key, value)| (text(key), value.map(text))).collect()
        };
        let has = |kind, key: &str, value: Option<&str>| set(kind).contains(&(key.into(), value.map(String::from)));
        assert!(has(Kind::Hooked, "LC_ALL", None) && has(Kind::Hooked, "LANG", Some("fr_FR.UTF-8")));
        assert!(has(Kind::Hooked, "LC_MESSAGES", Some("C")) && has(Kind::Hooked, "GIT_LITERAL_PATHSPECS", None));
        assert!(has(Kind::Read, "LC_ALL", Some("C")) && has(Kind::Read, "GIT_OPTIONAL_LOCKS", Some("0")));
        assert!(
            has(Kind::Write, "GIT_INDEX_FILE", None)
                && !set(Kind::Write).iter().any(|(key, _)| key == "GIT_OPTIONAL_LOCKS")
        );
    }

    #[test]
    fn the_variables_of_the_caller_win() {
        let git = Git::with_env([("A_TEST_VAR", "one"), ("A_TEST_VAR", "two")]);
        assert_eq!(git.read(Path::new("/"), "x").var("A_TEST_VAR"), Some("two".into()));
        assert_eq!(git.read(Path::new("/"), "x").var("NOT_A_TEST_VAR"), None);
    }
}
