use anyhow::{Context as _, Result, bail};
use engine::{Options, bridge, doctor, shell};
use protocol::{FaultReport, Process, Query, Reply};
use std::{
    env,
    io::Write as _,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::mpsc,
};

/// Gives the token of the forge to a file and not to the keyring. The tests use it.
const TOKEN_FILE_VARIABLE: &str = "APP_TOKEN_FILE";
/// Stops the notifications of the desktop. The tests use it.
const QUIET_VARIABLE: &str = "APP_QUIET";

const HELP: &str = "The engine of the app. The windows start it, so you do not have to.

  engine                 runs until the last work ends
  engine doctor          says what is missing and what the engine uses
  engine logs            prints the folder of the logs
  engine trace           writes the last operations in a file for ui.perfetto.dev
  engine stop [--now]    stops it after the turns that run, or now
  engine bridge hook     Claude Code calls it for each hook
  engine bridge mcp      Claude Code calls it for the tools of the app";

fn say(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn main() -> ExitCode {
    // The folders move before a part of the app opens a file in them.
    let taken = link::take_folders();
    let folder = link::state_folder();
    let arguments: Vec<String> = env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match arguments.as_slice() {
        [] => run(folder, taken),
        ["bridge", "hook"] => return bridge::hook(&folder),
        ["bridge", "mcp"] => bridge::mcp(&folder),
        ["doctor"] => {
            let (lines, good) = doctor::report(&folder, link::BUILD);
            say(&lines.join("\n"));
            return if good { ExitCode::SUCCESS } else { ExitCode::FAILURE };
        }
        ["logs"] => {
            say(&folder.join("logs").display().to_string());
            Ok(())
        }
        ["trace"] => dump(&folder),
        ["stop"] => doctor::stop(&folder, true),
        ["stop", "--now"] => doctor::stop(&folder, false),
        ["help" | "--help" | "-h"] => {
            say(HELP);
            Ok(())
        }
        _ => {
            let _ = writeln!(std::io::stderr(), "{HELP}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn dump(folder: &Path) -> Result<()> {
    match doctor::ask(folder, Query::Trace)? {
        Reply::Text(path) => say(&path),
        _ => bail!("the engine gave an unknown answer"),
    }
    Ok(())
}

fn run(folder: PathBuf, taken: std::io::Result<Vec<PathBuf>>) -> Result<()> {
    std::fs::create_dir_all(&folder).context("cannot make the state folder")?;
    let (faults, reports) = mpsc::channel::<FaultReport>();
    let _trace = trace::start(trace::Options {
        process: Process::Engine,
        build: link::BUILD.into(),
        folder: folder.clone(),
        faults: Box::new(move |report| drop(faults.send(report))),
    })?;
    link::log_taken(taken);
    let mut variables = Vec::new();
    if env::var_os(QUIET_VARIABLE).is_none()
        && let Some(path) = shell::path(&folder)
    {
        variables.push(("PATH".to_string(), path));
    }
    let options = Options {
        home: env::home_dir().context("the home folder is unknown")?,
        bridge: env::current_exe()?,
        env: variables,
        build: link::BUILD.into(),
        token_file: env::var_os(TOKEN_FILE_VARIABLE).is_some(),
        notify: env::var_os(QUIET_VARIABLE).is_none(),
        config: link::config_folder(),
        folder,
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().thread_name("engine").build()?;
    let result = runtime.block_on(engine::run(options, reports));
    // A `claude` that does not answer must not keep the process.
    runtime.shutdown_background();
    result.map(drop).inspect_err(|error| tracing::error!(code = "engine.start", %error, "The engine did not start"))
}
