//! The engine looks for a new version of the app in the releases of its repository, and puts it beside the current
//! one. Only an installed app of the releases does it. The next launch opens the new version.

use crate::Shared;
use std::{process::Stdio, time::Duration};
use update::{Found, GITHUB, Source};

/// The first look waits, so the start of the app has the network and the disk for itself. The start takes less than
/// a second, and the user expects the notice soon after the launch.
const FIRST_LOOK: Duration = Duration::from_secs(15);
/// When the updates are off, the engine reads the settings again after this time.
const OFF_PAUSE: Duration = Duration::from_secs(3600);
const TOKEN_LIMIT: Duration = Duration::from_secs(5);

pub async fn keep(engine: Shared) {
    let Some(install) = link::Install::here().filter(|_| !link::dev_build()) else { return };
    let client = match update::client() {
        Ok(client) => client,
        Err(error) => return tracing::warn!(%error, "the app cannot look for a new version"),
    };
    tokio::time::sleep(FIRST_LOOK).await;
    loop {
        let settings = engine.state().settings.update.clone();
        if settings.check_hours == 0 || settings.repo.is_empty() {
            tokio::time::sleep(OFF_PAUSE).await;
            continue;
        }
        let token = token(&engine, &settings.token_command).await;
        let source = Source { api: GITHUB, repo: &settings.repo, token: token.as_deref() };
        match update::look(&client, &source, &install, link::BUILD).await {
            Ok(Found::Latest) => tracing::debug!("the app has the last version"),
            Ok(Found::Ready(version)) => {
                tracing::info!(version, "a new version is ready, and the next launch opens it")
            }
            Err(error) => tracing::warn!(error = format!("{error:#}"), "the app did not get its new version"),
        }
        tokio::time::sleep(Duration::from_secs(u64::from(settings.check_hours) * 3600)).await;
    }
}

/// The token that the program of the settings gives. A public repository needs none, so a failure gives none.
async fn token(engine: &Shared, command: &[String]) -> Option<String> {
    let (program, args) = command.split_first()?;
    let run = tokio::process::Command::new(program)
        .args(args)
        .envs(engine.options.env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(TOKEN_LIMIT, run).await.ok()?.ok()?;
    let token = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success() && !token.is_empty()).then_some(token)
}
