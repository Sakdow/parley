use super::{
    Error, Kind, State,
    convert::{is_word, word_before},
    program::Program,
    rpc::{Pending, Rpc},
};
use crate::{Root, language, limits::MAX_QUERY_DOCUMENTS, position::Encoding};
use lsp_types::{CompletionItem, Diagnostic};
use protocol::Completion;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc, watch};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stage {
    Starting,
    Loading,
    Ready,
    Dead(String),
}

/// What the server said about itself.
pub(super) struct Caps {
    pub encoding: Encoding,
    pub pull: bool,
    triggers: Vec<String>,
    all: Value,
}

impl Caps {
    pub fn new(mut answer: Value, pulls: bool) -> Self {
        let all = answer["capabilities"].take();
        let triggers = all["completionProvider"]["triggerCharacters"].as_array().into_iter().flatten();
        Self {
            encoding: Encoding::of_server(all["positionEncoding"].as_str()),
            pull: pulls && !all["diagnosticProvider"].is_null(),
            triggers: triggers.filter_map(|text| text.as_str().map(str::to_owned)).collect(),
            all,
        }
    }

    pub fn supports(&self, provider: &str) -> bool {
        !matches!(self.all[provider], Value::Null | Value::Bool(false))
    }

    pub fn resolves(&self, provider: &str) -> bool {
        self.all[provider]["resolveProvider"] == true
    }

    /// Why the window asks for a completion at the end of `before`.
    pub fn completion_context(&self, before: &str) -> Value {
        let sign = before.chars().last().filter(|c| !is_word(*c)).map(String::from);
        match sign.filter(|sign| word_before(before).is_empty() && self.triggers.contains(sign)) {
            Some(sign) => json!({"triggerKind": 2, "triggerCharacter": sign}),
            None => json!({"triggerKind": 1}),
        }
    }

    fn syncs(&self) -> bool {
        let sync = &self.all["textDocumentSync"];
        sync.as_i64().or_else(|| sync["change"].as_i64()).unwrap_or(0) != 0
    }

    /// `None` if the server does not want the news. `Some(true)` if it wants the text too.
    fn save(&self) -> Option<bool> {
        match &self.all["textDocumentSync"]["save"] {
            Value::Null | Value::Bool(false) => None,
            save => Some(save["includeText"] == true),
        }
    }
}

struct Known {
    version: i32,
    text: Arc<str>,
    window: bool,
    used: Instant,
}

/// One running server: its connection, what it can do, and the documents that it has.
pub(super) struct Session {
    pub root: Root,
    pub kind: Kind,
    pub program: Program,
    pub rpc: Arc<Rpc>,
    pub stage: watch::Sender<Stage>,
    pub settings: OnceLock<Value>,
    pub stop: Notify,
    /// Wakes the task that asks for the problems.
    pub pull: Notify,
    caps: OnceLock<Caps>,
    known: Mutex<HashMap<String, Known>>,
    used: Mutex<Instant>,
    raw: Mutex<HashMap<String, Vec<Diagnostic>>>,
    completions: Mutex<Vec<(Completion, CompletionItem)>>,
    last_state: Mutex<Option<State>>,
}

impl Session {
    pub fn new(root: Root, kind: Kind, program: Program) -> (Arc<Self>, mpsc::UnboundedReceiver<Vec<u8>>) {
        let (rpc, queue) = Rpc::new();
        let session = Self {
            root,
            kind,
            program,
            rpc,
            stage: watch::Sender::new(Stage::Starting),
            settings: OnceLock::new(),
            stop: Notify::new(),
            pull: Notify::new(),
            caps: OnceLock::new(),
            known: Mutex::default(),
            used: Mutex::new(Instant::now()),
            raw: Mutex::default(),
            completions: Mutex::default(),
            last_state: Mutex::default(),
        };
        (Arc::new(session), queue)
    }

    pub fn key(&self) -> (Root, Kind) {
        (self.root.clone(), self.kind)
    }

    pub fn caps(&self) -> Option<&Caps> {
        self.caps.get()
    }

    pub fn set_caps(&self, caps: Caps) {
        let _ = self.caps.set(caps);
    }

    pub fn is_dead(&self) -> bool {
        matches!(*self.stage.borrow(), Stage::Dead(_))
    }

    pub fn is_ready(&self) -> bool {
        *self.stage.borrow() == Stage::Ready
    }

    pub async fn ready(&self) -> Result<&Caps, Error> {
        let mut stages = self.stage.subscribe();
        let stage = stages.wait_for(|stage| matches!(stage, Stage::Ready | Stage::Dead(_))).await;
        match (stage.as_deref(), self.caps()) {
            (Ok(Stage::Ready), Some(caps)) => Ok(caps),
            (Ok(Stage::Dead(reason)), _) => Err(self.down(reason)),
            _ => Err(self.down("")),
        }
    }

    pub fn down(&self, reason: &str) -> Error {
        Error::Down { server: self.kind, reason: reason.to_owned() }
    }

    pub async fn ended(&self) {
        let _ = self.stage.subscribe().wait_for(|stage| matches!(stage, Stage::Dead(_))).await;
    }

    pub fn touch(&self) {
        *lock(&self.used) = Instant::now();
    }

    pub fn idle_for(&self) -> Duration {
        lock(&self.used).elapsed()
    }

    /// Sends the current text of a document of the window. `text` runs under the lock, so the last text always wins.
    pub fn sync_window(&self, path: &str, text: impl FnOnce() -> Option<Arc<str>>) {
        if self.caps().is_none() {
            return;
        }
        let mut known = lock(&self.known);
        if let Some(text) = text() {
            self.put(&mut known, path, text, true);
            drop(known);
            self.pull.notify_one();
        }
    }

    /// Sends the text and then the request, with nothing between the two.
    pub fn ask(&self, path: &str, text: Arc<str>, method: &str, params: Value) -> Pending {
        let mut known = lock(&self.known);
        let window = known.get(path).is_some_and(|known| known.window);
        self.put(&mut known, path, text, window);
        self.rpc.request(method, params)
    }

    fn put(&self, known: &mut HashMap<String, Known>, path: &str, text: Arc<str>, window: bool) {
        self.touch();
        if let Some(document) = known.get_mut(path) {
            document.used = Instant::now();
            document.window |= window;
            if document.text == text {
                return;
            }
            document.version += 1;
            document.text = text.clone();
            if self.caps().is_some_and(Caps::syncs) {
                let document = json!({"uri": self.root.uri(path), "version": document.version});
                let change = json!({"textDocument": document, "contentChanges": [{"text": &*text}]});
                self.rpc.notify("textDocument/didChange", change);
            }
            return;
        }
        let language = language::id(path).unwrap_or("plaintext");
        let document = json!({"uri": self.root.uri(path), "languageId": language, "version": 1, "text": &*text});
        self.rpc.notify("textDocument/didOpen", json!({"textDocument": document}));
        known.insert(path.to_owned(), Known { version: 1, text, window, used: Instant::now() });
        let mut others: Vec<_> =
            known.iter().filter(|(_, known)| !known.window).map(|(path, known)| (known.used, path.clone())).collect();
        if others.len() > MAX_QUERY_DOCUMENTS {
            others.sort();
            self.forget(known, &others[0].1);
        }
    }

    fn forget(&self, known: &mut HashMap<String, Known>, path: &str) {
        if known.remove(path).is_some() {
            self.rpc.notify("textDocument/didClose", json!({"textDocument": {"uri": self.root.uri(path)}}));
        }
    }

    pub fn close(&self, path: &str) {
        self.forget(&mut lock(&self.known), path);
    }

    pub fn save(&self, path: &str) {
        let known = lock(&self.known);
        let (Some(document), Some(with_text)) = (known.get(path), self.caps().and_then(Caps::save)) else { return };
        let mut params = json!({"textDocument": {"uri": self.root.uri(path)}});
        if with_text {
            params["text"] = json!(&*document.text);
        }
        self.touch();
        self.rpc.notify("textDocument/didSave", params);
    }

    /// Closes the documents of the queries that changed on the disk. The next query reads them again.
    pub fn files_changed(&self, changes: &[(PathBuf, u8)]) {
        let mut known = lock(&self.known);
        for (path, _) in changes {
            let name = self.root.name(path);
            if known.get(&name).is_some_and(|known| !known.window) {
                self.forget(&mut known, &name);
            }
        }
        let events: Vec<_> = changes
            .iter()
            .filter(|(path, _)| self.kind.watches(path))
            .map(|(path, kind)| json!({"uri": crate::root::uri(path), "type": kind}))
            .collect();
        if !events.is_empty() {
            self.rpc.notify("workspace/didChangeWatchedFiles", json!({"changes": events}));
            drop(known);
            self.pull.notify_one();
        }
    }

    pub fn text(&self, path: &str) -> Option<Arc<str>> {
        lock(&self.known).get(path).map(|known| known.text.clone())
    }

    pub fn window_documents(&self) -> Vec<String> {
        lock(&self.known).iter().filter(|(_, known)| known.window).map(|(path, _)| path.clone()).collect()
    }

    pub fn raw(&self) -> MutexGuard<'_, HashMap<String, Vec<Diagnostic>>> {
        lock(&self.raw)
    }

    /// The items of the last completion, so the edits of the chosen one can follow.
    pub fn completions(&self) -> MutexGuard<'_, Vec<(Completion, CompletionItem)>> {
        lock(&self.completions)
    }

    /// The last state that the window received.
    pub fn last_state(&self) -> MutexGuard<'_, Option<State>> {
        lock(&self.last_state)
    }

    /// The answer to `workspace/configuration` for one section, for example `python.analysis`.
    pub fn setting(&self, section: Option<&str>) -> Value {
        let Some(settings) = self.settings.get() else { return Value::Null };
        section
            .into_iter()
            .flat_map(|section| section.split('.'))
            .fold(settings.clone(), |mut value, key| value[key].take())
    }
}

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The kind of change in the protocol: 1 created, 2 changed, 3 deleted.
pub(super) fn change_kind(path: &Path) -> u8 {
    let Ok(meta) = path.symlink_metadata() else { return 3 };
    match (meta.created(), meta.modified()) {
        (Ok(created), Ok(modified))
            if modified.duration_since(created).unwrap_or_default() < Duration::from_secs(2) =>
        {
            1
        }
        _ => 2,
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn reads_the_abilities_of_a_server() {
        let caps = Caps::new(
            json!({"capabilities": {
                "textDocumentSync": {"change": 2, "save": {"includeText": true}},
                "hoverProvider": true, "renameProvider": false, "definitionProvider": {},
                "completionProvider": {"triggerCharacters": [".", "("], "resolveProvider": true},
                "diagnosticProvider": {}, "positionEncoding": "utf-8",
            }}),
            false,
        );
        assert!(caps.supports("hoverProvider") && caps.supports("definitionProvider"));
        assert!(!caps.supports("renameProvider") && !caps.supports("referencesProvider"));
        assert!(caps.resolves("completionProvider") && !caps.pull && caps.syncs());
        assert_eq!((caps.save(), caps.encoding), (Some(true), Encoding::Utf8));
        assert_eq!(caps.completion_context("a.")["triggerKind"], 2);
        assert_eq!(caps.completion_context("a.b")["triggerKind"], 1);
        assert_eq!(caps.completion_context("a;")["triggerKind"], 1);
    }

    #[test]
    fn an_old_server_gives_a_number_for_the_sync() {
        let caps = |sync: Value| Caps::new(json!({"capabilities": {"textDocumentSync": sync}}), true);
        assert!(caps(json!(1)).syncs() && !caps(json!(0)).syncs() && !caps(Value::Null).syncs());
        assert_eq!(caps(json!(1)).save(), None);
        assert_eq!(caps(json!({"change": 1, "save": true})).save(), Some(false));
    }

    #[test]
    fn finds_the_kind_of_a_change() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a");
        assert_eq!(change_kind(&path), 3);
        std::fs::write(&path, "").unwrap();
        assert_eq!(change_kind(&path), 1);
        let later = std::time::SystemTime::now() + Duration::from_secs(60);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
        assert_eq!(change_kind(&path), 2);
    }
}
