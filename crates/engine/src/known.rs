//! What the engine knows and never writes in the database.

use protocol::{
    AppUpdate, ClaudeHealth, ClaudeModel, Gauge, Limits, Login, ServiceRead, Settings, SettingsFile, SetupItem, Share,
    TeamRead, TrackerRead,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;

/// The last limits, so a window shows them before the first turn.
const LIMITS: &str = "limits.json";
/// The settings that the file of the user had when the app last read or wrote it.
const SYNCED: &str = "synced.json";
/// The models of the last session, so the menus offer them before the first session of this run.
const MODELS: &str = "models.json";

/// The models that a version of Claude Code offers.
#[derive(Default, Serialize, Deserialize)]
struct Offer {
    version: Option<String>,
    models: Vec<ClaudeModel>,
}

pub struct Known {
    folder: PathBuf,
    inner: Mutex<Inner>,
    /// The engine looked for Claude Code at least one time.
    checked: watch::Sender<bool>,
}

#[derive(Default)]
struct Inner {
    limits: Option<Limits>,
    claude: ClaudeHealth,
    /// The version of Claude Code that gave the models.
    models_of: Option<String>,
    settings_file: SettingsFile,
    setup: Vec<SetupItem>,
    forge: ServiceRead,
    update: AppUpdate,
    teams: Vec<TeamRead>,
    tracker_read: Option<TrackerRead>,
}

impl Known {
    pub fn open(folder: &Path) -> Self {
        let offer: Offer = read(folder, MODELS).unwrap_or_default();
        let claude = ClaudeHealth { models: offer.models, ..ClaudeHealth::default() };
        let inner = Inner { limits: read(folder, LIMITS), claude, models_of: offer.version, ..Inner::default() };
        Self { folder: folder.to_owned(), inner: Mutex::new(inner), checked: watch::Sender::new(false) }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn limits(&self) -> Option<Limits> {
        self.inner().limits.clone()
    }

    /// Waits for the first check. The user can send a message as soon as the window opens.
    pub async fn claude_checked(&self) {
        let _ = self.checked.subscribe().wait_for(|checked| *checked).await;
    }

    pub fn settings_file(&self) -> SettingsFile {
        self.inner().settings_file.clone()
    }

    pub fn set_settings_file(&self, file: SettingsFile) -> bool {
        let mut inner = self.inner();
        let changed = inner.settings_file != file;
        inner.settings_file = file;
        changed
    }

    pub fn forge(&self) -> ServiceRead {
        self.inner().forge.clone()
    }

    /// Tells whether the forge answered for the first time, stopped or came back. The time of a later good read alone is
    /// not news.
    pub fn set_forge(&self, refusal: Option<protocol::Refusal>, now: protocol::Timestamp) -> bool {
        let mut inner = self.inner();
        let is_first = refusal.is_none() && inner.forge.at.is_none();
        let changed = is_first || inner.forge.refusal != refusal;
        if refusal.is_none() {
            inner.forge.at = Some(now);
        }
        inner.forge.refusal = refusal;
        changed
    }

    pub fn setup(&self) -> Vec<SetupItem> {
        self.inner().setup.clone()
    }

    pub fn set_setup(&self, items: Vec<SetupItem>) -> bool {
        let mut inner = self.inner();
        let changed = inner.setup != items;
        inner.setup = items;
        changed
    }

    pub fn update(&self) -> AppUpdate {
        self.inner().update.clone()
    }

    pub fn set_update(&self, update: AppUpdate) -> bool {
        let mut inner = self.inner();
        let changed = inner.update != update;
        inner.update = update;
        changed
    }

    pub fn teams(&self) -> Vec<TeamRead> {
        self.inner().teams.clone()
    }

    pub fn set_teams(&self, teams: Vec<TeamRead>) -> bool {
        let mut inner = self.inner();
        let changed = inner.teams != teams;
        inner.teams = teams;
        changed
    }

    pub fn tracker_read(&self) -> Option<TrackerRead> {
        self.inner().tracker_read.clone()
    }

    pub fn set_tracker_read(&self, read: Option<TrackerRead>) {
        self.inner().tracker_read = read;
    }

    pub fn synced(&self) -> Option<Settings> {
        read(&self.folder, SYNCED)
    }

    pub fn set_synced(&self, settings: &Settings) {
        write(&self.folder, SYNCED, settings);
    }

    pub fn claude(&self) -> ClaudeHealth {
        self.inner().claude.clone()
    }

    pub fn set_login(&self, login: Login) -> bool {
        let mut inner = self.inner();
        let changed = inner.claude.login != login;
        inner.claude.login = login;
        changed
    }

    /// The check of the program sees neither the models nor the login: they stay.
    pub fn set_claude(&self, health: ClaudeHealth) -> bool {
        let mut inner = self.inner();
        let health = ClaudeHealth { models: inner.claude.models.clone(), login: inner.claude.login.clone(), ..health };
        let changed = inner.claude != health;
        inner.claude = health;
        drop(inner);
        self.checked.send_replace(true);
        changed
    }

    /// The models came from the Claude Code that the last check found.
    pub fn models_are_current(&self) -> bool {
        let inner = self.inner();
        inner.models_of.is_some() && inner.models_of == inner.claude.version
    }

    /// Tells whether the list changed. The version of Claude Code goes with it.
    pub fn set_models(&self, models: Vec<ClaudeModel>) -> bool {
        let mut inner = self.inner();
        let version = inner.claude.version.clone();
        let changed = inner.claude.models != models;
        if !changed && inner.models_of == version {
            return false;
        }
        inner.claude.models.clone_from(&models);
        inner.models_of.clone_from(&version);
        drop(inner);
        write(&self.folder, MODELS, &Offer { version, models });
        changed
    }

    /// The stream gives only the two windows of the plan. The rest comes from the last complete answer.
    pub fn set_limits(&self, new: Limits) -> Limits {
        let mut inner = self.inner();
        let merged = merge(inner.limits.take(), new);
        inner.limits = Some(merged.clone());
        drop(inner);
        write(&self.folder, LIMITS, &merged);
        merged
    }
}

fn read<T: DeserializeOwned>(folder: &Path, file: &str) -> Option<T> {
    std::fs::read(folder.join(file)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn write(folder: &Path, file: &str, value: &impl Serialize) {
    let written = serde_json::to_vec(value).map_err(std::io::Error::from);
    if let Err(error) = written.and_then(|bytes| std::fs::write(folder.join(file), bytes)) {
        tracing::warn!(%error, file, "a file of the engine was not written");
    }
}

fn merge(old: Option<Limits>, new: Limits) -> Limits {
    let Some(old) = old else { return new };
    let keep = |new: Option<Gauge>, old: Option<Gauge>| new.or(old);
    let list = |new: Vec<(String, Gauge)>, old| if new.is_empty() { old } else { new };
    let shares = |new: Vec<Share>, old| if new.is_empty() { old } else { new };
    let reached = new.reached_after(&old);
    Limits {
        five_hours: keep(new.five_hours, old.five_hours),
        week: keep(new.week, old.week),
        others: list(new.others, old.others),
        heavy: shares(new.heavy, old.heavy),
        reached,
        credits: new.credits.or(old.credits),
        at: new.at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Credits, PlanLimit, Reached, Timestamp};

    fn gauge(percent: f32) -> Option<Gauge> {
        Some(Gauge { percent, resets_at: None })
    }

    #[test]
    fn a_short_answer_keeps_the_details_of_the_last_long_one() {
        let folder = tempfile::tempdir().unwrap();
        let known = Known::open(folder.path());
        let heavy = vec![Share { label: "long_context".into(), percent: 40., advice: String::new() }];
        known.set_limits(Limits { five_hours: gauge(10.), week: gauge(3.), heavy: heavy.clone(), ..Limits::default() });
        let merged = known.set_limits(Limits { five_hours: gauge(12.), at: Timestamp(9), ..Limits::default() });
        assert_eq!((merged.five_hours, merged.week, &merged.heavy), (gauge(12.), gauge(3.), &heavy));
        assert_eq!(Known::open(folder.path()).limits(), Some(merged), "the next engine starts with them");
    }

    #[test]
    fn a_turn_that_says_only_the_limit_keeps_the_amount_of_the_credits() {
        let folder = tempfile::tempdir().unwrap();
        let known = Known::open(folder.path());
        let credits = Some(Credits { on: true, used: Some(1_240), ..Credits::default() });
        known.set_limits(Limits { five_hours: gauge(90.), credits: credits.clone(), ..Limits::default() });
        let (limit, ends_at) = (PlanLimit::FiveHours, Some(Timestamp(100)));
        let reached = Some(Reached { limit, since: Timestamp(9), ends_at, paid: true });
        let paid = known.set_limits(Limits { reached, at: Timestamp(9), ..Limits::default() });
        assert_eq!((paid.credits, paid.reached), (credits, reached));
        let room = known.set_limits(Limits { five_hours: gauge(3.), at: Timestamp(50), ..Limits::default() });
        assert_eq!(room.reached.unwrap().ends_at, Some(Timestamp(50)), "the limit ended before its time");
    }

    #[test]
    fn the_models_of_the_last_session_outlive_the_engine_and_the_check_of_the_program() {
        let folder = tempfile::tempdir().unwrap();
        let known = Known::open(folder.path());
        let opus = ClaudeModel {
            value: "opus".into(),
            name: "Opus 5.5".into(),
            text: String::new(),
            resolved: "claude-opus-5-5".into(),
            older: false,
            efforts: Vec::new(),
        };
        let version = |text: &str| ClaudeHealth { version: Some(text.into()), ..ClaudeHealth::default() };
        known.set_claude(version("2.1.348"));
        assert!(!known.models_are_current());
        assert!(known.set_models(vec![opus.clone()]));
        assert!(!known.set_models(vec![opus.clone()]), "the same list changes nothing");
        assert!(known.models_are_current());
        known.set_claude(version("2.1.348"));
        assert_eq!(known.claude().models, std::slice::from_ref(&opus));
        let next = Known::open(folder.path());
        assert_eq!(next.claude().models, std::slice::from_ref(&opus));
        next.set_claude(version("2.1.348"));
        assert!(next.models_are_current(), "the next engine knows the version of its list");
        next.set_claude(version("2.1.354"));
        assert!(!next.models_are_current(), "a new Claude Code can offer other models");
        assert_eq!(next.claude().models, [opus], "the old list stays until the new one comes");
    }
}
