//! What a person reads when something does not work: the programs, the folders and the answer of the engine.

use crate::shell;
use anyhow::{Result, bail};
use protocol::{
    Query, Reply, RequestId,
    wire::{self, ClientKind, FromEngine, ToEngine},
};
use std::{path::Path, process::Command, time::Instant};

/// Asks one question to the engine that runs.
pub fn ask(folder: &Path, query: Query) -> Result<Reply> {
    let (mut reader, mut writer) = link::connect(folder, ClientKind::Tool)?;
    let id = RequestId::new();
    wire::write(&mut writer, &ToEngine::Query { id: id.clone(), query })?;
    let mut line = Vec::new();
    while let Some(frame) = wire::read::<FromEngine>(&mut reader, &mut line)? {
        if let FromEngine::Reply { id: answered, result } = frame
            && answered == id
        {
            return Ok(result?);
        }
    }
    bail!("the engine stopped before its answer")
}

pub fn stop(folder: &Path, when_idle: bool) -> Result<()> {
    let (_reader, mut writer) = link::connect(folder, ClientKind::Tool)?;
    Ok(wire::write(&mut writer, &ToEngine::Shutdown { when_idle, by: None })?)
}

/// One line for each check. `false` if one of them blocks the app.
pub fn report(folder: &Path, build: &str) -> (Vec<String>, bool) {
    let mut lines = vec![format!("build      {build}"), format!("state      {}", folder.display())];
    let mut good = true;
    let path = shell::path(folder).or_else(|| std::env::var("PATH").ok()).unwrap_or_default();
    for (name, argument, needed) in [("git", "--version", true), ("claude", "--version", true)] {
        let output = Command::new(name).arg(argument).env("PATH", &path).output();
        match output {
            Ok(output) if output.status.success() => {
                lines.push(format!("{name:<10} {}", String::from_utf8_lossy(&output.stdout).trim()));
            }
            _ => {
                good &= !needed;
                lines.push(format!("{name:<10} not found. Install it, or add its folder to the PATH of your shell"));
            }
        }
    }
    let start = Instant::now();
    match ask(folder, Query::EngineStats) {
        Ok(Reply::Stats(stats)) => {
            let megabytes = |bytes: u64| bytes / 1024 / 1024;
            lines.push(format!(
                "engine     process {}, {} s, answers in {} µs",
                stats.pid,
                stats.uptime_secs,
                start.elapsed().as_micros()
            ));
            lines.push(format!("memory     {} MB", megabytes(stats.memory_bytes)));
            lines.push(format!(
                "disk       {} MB of data, {} MB of outputs",
                megabytes(stats.db_bytes),
                megabytes(stats.blob_bytes)
            ));
            lines.push(format!("claude     {} processes, {} windows", stats.claude_processes, stats.windows));
            for (name, count, median, slow) in stats.timings {
                lines.push(format!("{name:<24} {count:>7} times  {median:>7} µs median  {slow:>7} µs slowest 1 %"));
            }
        }
        Ok(_) => lines.push("engine     gave an unknown answer. Stop it, then start the app again".into()),
        Err(_) => lines.push(format!(
            "engine     does not run. It starts with the app (this tool uses {} MB)",
            trace::memory::usage().bytes() >> 20
        )),
    }
    (lines, good)
}
