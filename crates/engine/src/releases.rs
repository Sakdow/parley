//! The engine looks for a new version of the app in the releases of its repository, and puts it beside the current
//! one. Only an installed app of the releases does it. The next launch opens the new version, on trial until its engine
//! serves.

use crate::{Shared, blocking};
use protocol::{Refusal, RefusalCode};
use std::{process::Stdio, time::Duration};
use update::{Found, GITHUB, Source};

/// The first look waits, so the start of the app has the network and the disk for itself. The start takes less than
/// a second, and the user expects the notice soon after the launch.
const FIRST_LOOK: Duration = Duration::from_secs(15);
/// When the updates are off, the engine reads the settings again after this time.
const OFF_PAUSE: Duration = Duration::from_secs(3600);
const TOKEN_LIMIT: Duration = Duration::from_secs(5);

/// One look at a time, so the look that the user asks for and the regular look never write the same version.
static LOOKING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn keep(engine: Shared) {
    let Some(install) = installed() else { return };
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
        if let Err(error) = look(&engine, &client, &install).await {
            tracing::warn!(error = format!("{error:#}"), "the app did not get its new version");
        }
        tokio::time::sleep(Duration::from_secs(u64::from(settings.check_hours) * 3600)).await;
    }
}

/// A look that the user asks for, without the wait of the regular looks. The windows then see the new version.
pub async fn look_now(engine: &Shared) -> Result<(), Refusal> {
    let Some(install) = installed() else {
        return Err(Refusal::new(RefusalCode::Invalid, "Only an installed release updates itself"));
    };
    if engine.state().settings.update.repo.is_empty() {
        return Err(Refusal::new(RefusalCode::NotConfigured, "No repository for updates in the settings"));
    }
    let client = update::client().map_err(|error| Refusal::new(RefusalCode::Failed, error.to_string()))?;
    look(engine, &client, &install).await.map(drop).map_err(|error| {
        tracing::warn!(error = format!("{error:#}"), "the app did not get its new version");
        Refusal::new(RefusalCode::Offline, "No answer from GitHub")
    })
}

/// The engine serves, so a version on trial stays.
pub async fn started() {
    let Some(install) = installed() else { return };
    blocking(move || {
        if let Err(error) = install.end_trial(link::BUILD) {
            tracing::warn!(%error, "the next launch can go back to the version before this one");
        }
    })
    .await;
}

/// The update that did not start, when the launcher opened this version again.
pub fn went_back() -> Option<String> {
    installed()?.went_back()
}

/// Only an installed app of the releases updates itself.
fn installed() -> Option<link::Install> {
    link::Install::here().filter(|_| !link::dev_build())
}

async fn look(engine: &Shared, client: &update::Client, install: &link::Install) -> anyhow::Result<Found> {
    let _alone = LOOKING.lock().await;
    let settings = engine.state().settings.update.clone();
    let token = token(engine, &settings.token_command).await;
    let experimental = settings.experimental;
    let source = Source { api: GITHUB, repo: &settings.repo, token: token.as_deref(), experimental };
    let found = update::look(client, &source, install, link::BUILD).await?;
    match &found {
        Found::Latest => tracing::debug!("the app has the last version"),
        Found::Ready(version) => tracing::info!(version, "a new version is ready, and the next launch opens it"),
        Found::Refused(version) => {
            tracing::info!(version, "the last version did not start here, so the app keeps its own")
        }
    }
    Ok(found)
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
