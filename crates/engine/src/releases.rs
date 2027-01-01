//! The engine looks for a new version of the app in the releases of its repository, and puts it beside the current
//! one. Only an installed app of the releases does it. The next launch opens the new version, on trial until its engine
//! serves.

use crate::{Shared, blocking};
use protocol::{AppUpdate, Live, Refusal, RefusalCode, Timestamp, UpdateState};
use std::{process::Stdio, time::Duration};
use update::{Found, GITHUB, Source};

/// The first look waits, so the start of the app has the network and the disk for itself. The start takes less than
/// a second, and the user expects the notice soon after the launch.
const FIRST_LOOK: Duration = Duration::from_secs(15);
/// How often the engine compares the date with the one of the last look. One long wait would stop while the computer
/// sleeps, and the look would come hours late.
const TICK: Duration = Duration::from_secs(60);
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
    let mut last = None;
    loop {
        let settings = engine.state().settings.update.clone();
        let now = Timestamp::now();
        if !settings.repo.is_empty() && is_due(settings.check_hours, last, now) {
            last = Some(now);
            // The windows hear a failure, and the next look tries again.
            let _ = look(&engine, &client, &install, false).await;
        }
        tokio::time::sleep(TICK).await;
    }
}

/// `true` when the time between two looks is over. A last look in the future comes from a clock that went back.
fn is_due(hours: u32, last: Option<Timestamp>, now: Timestamp) -> bool {
    let every = Duration::from_secs(u64::from(hours) * 3600);
    hours > 0 && last.is_none_or(|last| now < last || now.since(last) >= every)
}

/// A look that the user asks for, without the wait of the regular looks. With `take`, it also installs the version when
/// the automatic updates are off.
pub async fn look_now(engine: &Shared, take: bool) -> Result<(), Refusal> {
    let Some(install) = installed() else {
        return Err(Refusal::new(RefusalCode::Invalid, "Only an installed release updates itself"));
    };
    if engine.state().settings.update.repo.is_empty() {
        return Err(Refusal::new(RefusalCode::NotConfigured, "No repository for updates in the settings"));
    }
    let client = update::client().map_err(|error| Refusal::new(RefusalCode::Failed, error.to_string()))?;
    look(engine, &client, &install, take).await.map_err(|reason| Refusal::new(RefusalCode::Failed, reason))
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

/// Tells the windows each step. The error is the reason that they show.
async fn look(engine: &Shared, client: &update::Client, install: &link::Install, take: bool) -> Result<(), String> {
    let _alone = LOOKING.lock().await;
    let settings = engine.state().settings.update.clone();
    let token = token(engine, &settings.token_command).await;
    let experimental = settings.experimental;
    let source = Source { api: GITHUB, repo: &settings.repo, token: token.as_deref(), experimental };
    let before = engine.known.update();
    let told = |version: &str, step| {
        let state = UpdateState::Running { version: version.into(), step };
        tell(engine, AppUpdate { state, failed: None, looked_at: before.looked_at });
    };
    let found = update::look(client, &source, install, link::BUILD, take || settings.automatic, &told).await;
    let found = match found {
        Ok(found) => found,
        Err(error) => {
            tracing::warn!(error = format!("{error:#}"), "the app did not get its new version");
            let reason = update::reason(&error);
            // A version that waited before this look still waits.
            tell(engine, AppUpdate { failed: Some(reason.clone()), ..before });
            return Err(reason);
        }
    };
    let state = match found {
        Found::Latest => {
            tracing::debug!("the app has the last version");
            UpdateState::None
        }
        Found::Offered(version) => {
            tracing::info!(version, "a new version exists, and the automatic updates are off");
            UpdateState::Offered { version }
        }
        Found::Ready(version) => {
            tracing::info!(version, "a new version is ready, and the next launch opens it");
            UpdateState::Ready { version }
        }
        Found::Refused(version) => {
            tracing::info!(version, "the last version did not start here, so the app keeps its own");
            UpdateState::None
        }
    };
    tell(engine, AppUpdate { state, failed: None, looked_at: Some(Timestamp::now()) });
    Ok(())
}

fn tell(engine: &Shared, update: AppUpdate) {
    if engine.known.set_update(update.clone()) {
        engine.live(Live::Update(update));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_follows_the_date_and_the_settings_of_now() {
        let now = Timestamp::from_secs(1_000_000);
        let ago = |minutes: u64| Some(now - Duration::from_secs(minutes * 60));
        assert!(is_due(1, None, now), "the first look");
        assert!(!is_due(1, ago(59), now));
        assert!(is_due(1, ago(60), now));
        assert!(is_due(1, ago(9 * 60), now), "the computer slept");
        assert!(is_due(1, Some(now + Duration::from_secs(60)), now), "the clock went back");
        assert!(!is_due(6, ago(60), now) && is_due(1, ago(60), now), "a shorter time in the settings applies at once");
        assert!(!is_due(0, None, now) && !is_due(0, ago(9 * 60), now), "zero turns the updates off");
    }
}
