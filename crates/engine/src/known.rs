//! What the engine knows and never writes in the database.

use protocol::{ClaudeHealth, Gauge, Limits, SettingsFile, SetupItem, Share};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};
use tokio::sync::watch;

/// The last limits, so a window shows them before the first turn.
const FILE: &str = "limits.json";

pub struct Known {
    file: PathBuf,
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
        let file = folder.join(FILE);
        let limits = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self { file, inner: Mutex::new(Inner { limits, ..Inner::default() }), checked: watch::Sender::new(false) }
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

    pub fn set_claude(&self, health: ClaudeHealth) -> bool {
        let mut inner = self.inner();
        let changed = inner.claude != health;
        inner.claude = health;
        drop(inner);
        self.checked.send_replace(true);
        changed
    }

    /// The stream gives only the two windows of the plan. The rest comes from the last complete answer.
    pub fn set_limits(&self, new: Limits) -> Limits {
        let mut inner = self.inner();
        let merged = merge(inner.limits.take(), new);
        inner.limits = Some(merged.clone());
        drop(inner);
        let written = serde_json::to_vec(&merged).map_err(std::io::Error::from);
        if let Err(error) = written.and_then(|bytes| std::fs::write(&self.file, bytes)) {
            tracing::warn!(%error, "the limits were not written");
        }
        merged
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
}
