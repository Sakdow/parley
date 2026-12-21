//! What the engine knows and never writes in the database.

use protocol::{ClaudeHealth, ClaudeModel, Gauge, Limits, SettingsFile, SetupItem, Share};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;

/// The last limits, so a window shows them before the first turn.
const LIMITS: &str = "limits.json";
/// The models of the last session, so the menus offer them before the first session of this run.
const MODELS: &str = "models.json";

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
    settings_file: SettingsFile,
    setup: Vec<SetupItem>,
}

impl Known {
    pub fn open(folder: &Path) -> Self {
        let claude = ClaudeHealth { models: read(folder, MODELS).unwrap_or_default(), ..ClaudeHealth::default() };
        let inner = Inner { limits: read(folder, LIMITS), claude, ..Inner::default() };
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

    pub fn setup(&self) -> Vec<SetupItem> {
        self.inner().setup.clone()
    }

    pub fn set_setup(&self, items: Vec<SetupItem>) -> bool {
        let mut inner = self.inner();
        let changed = inner.setup != items;
        inner.setup = items;
        changed
    }

    pub fn claude(&self) -> ClaudeHealth {
        self.inner().claude.clone()
    }

    /// The check of the program does not see the models: they stay.
    pub fn set_claude(&self, health: ClaudeHealth) -> bool {
        let mut inner = self.inner();
        let health = ClaudeHealth { models: inner.claude.models.clone(), ..health };
        let changed = inner.claude != health;
        inner.claude = health;
        drop(inner);
        self.checked.send_replace(true);
        changed
    }

    pub fn set_models(&self, models: Vec<ClaudeModel>) -> bool {
        let mut inner = self.inner();
        if inner.claude.models == models {
            return false;
        }
        inner.claude.models.clone_from(&models);
        drop(inner);
        write(&self.folder, MODELS, &models);
        true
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
    Limits {
        five_hours: keep(new.five_hours, old.five_hours),
        week: keep(new.week, old.week),
        others: list(new.others, old.others),
        heavy: shares(new.heavy, old.heavy),
        at: new.at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::Timestamp;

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
        assert!(known.set_models(vec![opus.clone()]));
        assert!(!known.set_models(vec![opus.clone()]), "the same list changes nothing");
        known.set_claude(ClaudeHealth { version: Some("2.1.348".into()), ..ClaudeHealth::default() });
        assert_eq!(known.claude().models, std::slice::from_ref(&opus));
        assert_eq!(Known::open(folder.path()).claude().models, [opus]);
    }
}
