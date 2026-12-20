use super::merge::{self, Rest};
use crate::{Shared, failed, files::replace};
use notify::{RecursiveMode, Watcher as _};
use protocol::*;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const SETTINGS: &str = "settings.json";
const GUIDE_FILE: &str = "README.md";
const GUIDE: &str = include_str!("../../../../docs/configuration.md");
/// An editor writes a file in more than one step.
const SETTLE: Duration = Duration::from_millis(100);

/// Tells the task that the settings of the app changed.
pub struct File(UnboundedSender<News>);

enum News {
    Settings,
    Disk { prompts: bool, settings: bool },
}

impl File {
    pub fn new() -> (Self, Task) {
        let (news, received) = unbounded_channel();
        (Self(news.clone()), Task { news, received, text: String::new(), rest: Vec::new(), broken: false })
    }

    pub fn settings_changed(&self) {
        let _ = self.0.send(News::Settings);
    }
}

/// One task reads and writes the file, so an old text never goes over a new one.
pub struct Task {
    news: UnboundedSender<News>,
    received: UnboundedReceiver<News>,
    /// The last text of the file that the app read or wrote.
    text: String,
    rest: Vec<Rest>,
    /// The file is not JSON. The app does not write it until the user corrects it.
    broken: bool,
}

/// The file after its first read.
pub struct Opened {
    task: Task,
    path: PathBuf,
    _watcher: Option<notify::RecommendedWatcher>,
}

/// Reads the file a first time. The engine waits for it before it accepts a window, so a window never changes the
/// settings that the file is about to replace.
pub async fn open(engine: &Shared, mut task: Task) -> Option<Opened> {
    let folder = engine.options.config.clone();
    let path = folder.join(SETTINGS);
    if let Err(error) = prepare(&folder) {
        tracing::error!(code = "config.folder", %error, "The folder of the settings is not writable");
        return None;
    }
    // The watch starts before the first read, so no change is lost between the two.
    let watcher = watch(&folder, task.news.clone());
    task.read(engine, &path).await;
    task.write(engine, &path);
    Some(Opened { task, path, _watcher: watcher })
}

/// Keeps the file and the settings of the app equal.
pub async fn run(engine: Shared, opened: Option<Opened>) {
    let Some(Opened { mut task, path, _watcher }) = opened else { return };
    // The file can turn the gauges off, so they wait for its first read.
    tokio::spawn(crate::sessions::keep_limits(engine.clone()));
    while let Some(first) = task.received.recv().await {
        tokio::time::sleep(SETTLE).await;
        let (mut prompts, mut settings, mut disk) = (false, false, false);
        let mut all = vec![first];
        while let Ok(next) = task.received.try_recv() {
            all.push(next);
        }
        for news in all {
            match news {
                News::Settings => settings = true,
                News::Disk { prompts: p, settings: s } => {
                    prompts |= p;
                    disk |= s;
                }
            }
        }
        if prompts {
            engine.live(Live::PromptsChanged);
        }
        if disk {
            task.read(&engine, &path).await;
        }
        if settings {
            task.write(&engine, &path);
        }
    }
}

impl Task {
    async fn read(&mut self, engine: &Shared, path: &Path) {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return show(engine, path, None),
            Err(error) => return self.refuse(engine, path, &error.to_string()),
        };
        if text == self.text {
            return;
        }
        let known = serde_json::from_str::<Value>(&self.text).ok();
        self.text.clone_from(&text);
        let value: Value = match serde_json::from_str(if text.trim().is_empty() { "{}" } else { &text }) {
            Ok(value @ Value::Object(_)) => value,
            Ok(_) => return self.refuse(engine, path, "the file must start with {"),
            Err(error) => return self.refuse(engine, path, &error.to_string()),
        };
        self.broken = false;
        let current = engine.state().settings.clone();
        let (settings, rest) = merge::from_file(&value, &current, known.as_ref());
        self.rest = rest;
        let ignored = self.rest.iter().map(|line| (line.path.join("."), line.reason.clone())).collect::<Vec<_>>();
        show(engine, path, (!ignored.is_empty()).then_some(SettingsProblem::Ignored { settings: ignored }));
        if settings != current {
            let (done, applied) = tokio::sync::oneshot::channel();
            engine.brain.command(CommandId::new(), Command::UpdateSettings(settings.into()), move |result| {
                let _ = done.send(result);
            });
            // The services that start after the first read see the settings of the file.
            if let Ok(Err(refusal)) = applied.await {
                tracing::error!(code = "config.apply", error = %refusal, "The settings of the file do not apply");
                engine.trouble(None, refusal);
            }
        }
    }

    fn refuse(&mut self, engine: &Shared, path: &Path, reason: &str) {
        self.broken = true;
        show(engine, path, Some(SettingsProblem::NotReadable { reason: reason.into() }));
    }

    fn write(&mut self, engine: &Shared, path: &Path) {
        if self.broken {
            return;
        }
        let value = merge::to_file(&engine.state().settings, &self.rest);
        if serde_json::from_str::<Value>(&self.text).is_ok_and(|known| known == value) {
            return;
        }
        let text = format!("{value:#}\n");
        match replace(path, text.as_bytes()) {
            Ok(()) => self.text = text,
            Err(error) => {
                tracing::error!(code = "config.write", %error, "The settings file is not written");
                engine.trouble(None, failed(error));
            }
        }
    }
}

fn show(engine: &Shared, path: &Path, problem: Option<SettingsProblem>) {
    if let Some(problem) = &problem {
        tracing::warn!(?problem, "the settings of the user have an error");
    }
    let file = SettingsFile { path: path.into(), problem };
    if engine.known.set_settings_file(file.clone()) {
        engine.live(Live::SettingsFile(file));
    }
}

fn prepare(folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder.join("prompts"))?;
    let guide = folder.join(GUIDE_FILE);
    if std::fs::read_to_string(&guide).is_ok_and(|known| known == GUIDE) {
        return Ok(());
    }
    replace(&guide, GUIDE.as_bytes())
}

fn watch(folder: &Path, news: UnboundedSender<News>) -> Option<notify::RecommendedWatcher> {
    let on_event = move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        let settings = event.paths.iter().any(|path| path.file_name().is_some_and(|name| name == SETTINGS));
        let prompts = event.paths.iter().any(|path| path.extension().is_some_and(|end| end == "md"));
        if settings || prompts {
            let _ = news.send(News::Disk { prompts, settings });
        }
    };
    let watcher = notify::recommended_watcher(on_event).and_then(|mut watcher| {
        watcher.watch(folder, RecursiveMode::Recursive)?;
        Ok(watcher)
    });
    watcher.inspect_err(|error| tracing::warn!(%error, "the folder of the settings has no watcher")).ok()
}
