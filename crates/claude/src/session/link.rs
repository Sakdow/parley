use super::Error;
use crate::{Event, MessageState};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Notify, mpsc, oneshot, watch};

/// What the methods of the session and its tasks share. No lock is held during a wait.
pub(super) struct Link {
    out: Mutex<Outgoing>,
    pub wake: Notify,
    requests: Mutex<Requests>,
    asked: Mutex<HashSet<String>>,
    gone: watch::Sender<bool>,
    stopping: AtomicBool,
    events: mpsc::UnboundedSender<Event>,
}

/// Lines to write. The urgent ones pass before the messages.
#[derive(Default)]
struct Outgoing {
    urgent: VecDeque<String>,
    messages: VecDeque<(String, String)>,
    closed: bool,
    /// Each message of the app, and whether the user waits for its answer. Claude Code writes them back, as the messages
    /// of claude.ai and the Claude app.
    sent: HashMap<String, bool>,
}

#[derive(Default)]
struct Requests {
    last: u64,
    waiting: HashMap<String, Waiting>,
}

/// Who waits for the answer to a request.
pub(super) enum Waiting {
    Caller(oneshot::Sender<Result<Value, String>>),
    Start,
    Fill,
}

pub(super) enum Next {
    Line(String),
    Nothing,
    End,
}

pub(super) fn context_request() -> Value {
    json!({"subtype": "get_context_usage", "detail": "summary"})
}

impl Link {
    pub fn new() -> (Arc<Self>, mpsc::UnboundedReceiver<Event>) {
        let (events, receiver) = mpsc::unbounded_channel();
        let link = Self {
            out: Mutex::default(),
            wake: Notify::new(),
            requests: Mutex::default(),
            asked: Mutex::default(),
            gone: watch::Sender::new(false),
            stopping: AtomicBool::new(false),
            events,
        };
        (Arc::new(link), receiver)
    }

    pub fn show(&self, event: Event) {
        match &event {
            Event::Permission(permission) => {
                lock(&self.asked).insert(permission.id.clone());
            }
            Event::PermissionGone { id } if !lock(&self.asked).remove(id) => return,
            _ => {}
        }
        let _ = self.events.send(event);
    }

    pub fn next(&self) -> Next {
        let mut out = lock(&self.out);
        let line = out.urgent.pop_front().or_else(|| out.messages.pop_front().map(|(_, line)| line));
        match line {
            Some(line) => Next::Line(line),
            None if out.closed => Next::End,
            None => Next::Nothing,
        }
    }

    pub fn close(&self) {
        lock(&self.out).closed = true;
        self.wake.notify_one();
    }

    pub fn queue(&self, id: String, line: &Value, asks: bool) -> Result<(), Error> {
        let mut out = lock(&self.out);
        if out.closed {
            return Err(Error::Gone);
        }
        out.sent.insert(id.clone(), asks);
        out.messages.push_back((id, format!("{line}\n")));
        self.wake.notify_one();
        Ok(())
    }

    pub fn is_mine(&self, id: &str) -> bool {
        lock(&self.out).sent.contains_key(id)
    }

    /// The app sent this message, and the user waits for its answer.
    pub fn asks(&self, id: &str) -> bool {
        lock(&self.out).sent.get(id).copied().unwrap_or_default()
    }

    /// Removes the messages that are not written.
    pub fn drop_messages(&self) -> Vec<String> {
        let dropped: Vec<String> = lock(&self.out).messages.drain(..).map(|(id, _)| id).collect();
        for id in &dropped {
            self.show(Event::Message { id: id.clone(), state: MessageState::Cancelled });
        }
        dropped
    }

    pub fn urgent(&self, line: &Value) -> Result<(), Error> {
        let mut out = lock(&self.out);
        if out.closed {
            return Err(Error::Gone);
        }
        out.urgent.push_back(format!("{line}\n"));
        self.wake.notify_one();
        Ok(())
    }

    pub fn answer(&self, id: &str, body: Value) -> Result<(), Error> {
        if !lock(&self.asked).remove(id) {
            return Err(Error::NotWaiting);
        }
        self.reply(id, body)
    }

    pub fn reply(&self, id: &str, body: Value) -> Result<(), Error> {
        let response = json!({"subtype": "success", "request_id": id, "response": body});
        self.urgent(&json!({"type": "control_response", "response": response}))
    }

    pub fn refuse(&self, id: &str, reason: &str) -> Result<(), Error> {
        let response = json!({"subtype": "error", "request_id": id, "error": reason});
        self.urgent(&json!({"type": "control_response", "response": response}))
    }

    pub fn ask(&self, request: Value, waiting: Waiting) -> Result<String, Error> {
        let id = {
            let mut requests = lock(&self.requests);
            requests.last += 1;
            let id = format!("app_{}", requests.last);
            requests.waiting.insert(id.clone(), waiting);
            id
        };
        let sent = self.urgent(&json!({"type": "control_request", "request_id": id, "request": request}));
        if let Err(error) = sent {
            lock(&self.requests).waiting.remove(&id);
            return Err(error);
        }
        Ok(id)
    }

    pub async fn request(&self, body: Value, wait: Duration) -> Result<Value, Error> {
        let (sender, receiver) = oneshot::channel();
        let id = self.ask(body, Waiting::Caller(sender))?;
        match tokio::time::timeout(wait, receiver).await {
            Ok(Ok(Ok(reply))) => Ok(reply),
            Ok(Ok(Err(reason))) => Err(Error::Refused(reason)),
            Ok(Err(_)) => Err(Error::Gone),
            Err(_) => {
                lock(&self.requests).waiting.remove(&id);
                Err(Error::Silent(wait))
            }
        }
    }

    pub fn take(&self, id: &str) -> Option<Waiting> {
        lock(&self.requests).waiting.remove(id)
    }

    /// The process ended. Nothing waits for it any more.
    pub fn end(&self) {
        {
            let mut out = lock(&self.out);
            out.closed = true;
            out.urgent.clear();
            out.messages.clear();
        }
        self.wake.notify_one();
        lock(&self.requests).waiting.clear();
        lock(&self.asked).clear();
        self.gone.send_replace(true);
    }

    /// The app sends signals to the process, so a `SIGKILL` comes from it.
    pub fn stopping(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }

    pub fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    pub fn is_gone(&self) -> bool {
        *self.gone.borrow()
    }

    pub async fn wait_gone(&self, wait: Duration) -> bool {
        let mut gone = self.gone.subscribe();
        tokio::time::timeout(wait, gone.wait_for(|gone| *gone)).await.is_ok()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(link: &Link) -> Option<Value> {
        match link.next() {
            Next::Line(line) => Some(serde_json::from_str(&line).unwrap()),
            Next::Nothing | Next::End => None,
        }
    }

    #[tokio::test]
    async fn a_request_passes_before_the_messages() {
        let (link, _events) = Link::new();
        link.queue("m1".into(), &json!("one"), true).unwrap();
        link.queue("m2".into(), &json!("two"), true).unwrap();
        link.ask(json!({"subtype": "interrupt"}), Waiting::Fill).unwrap();
        assert_eq!(line(&link).unwrap()["request"]["subtype"], "interrupt");
        assert_eq!(line(&link).unwrap(), "one");
        assert_eq!(link.drop_messages(), ["m2"]);
        assert!(line(&link).is_none());
    }

    #[tokio::test]
    async fn an_answer_goes_once_and_only_to_an_open_question() {
        let (link, _events) = Link::new();
        assert_eq!(link.answer("r", json!({})), Err(Error::NotWaiting));
        lock(&link.asked).insert("r".into());
        assert_eq!(link.answer("r", json!({})), Ok(()));
        assert_eq!(link.answer("r", json!({})), Err(Error::NotWaiting));
        lock(&link.asked).insert("late".into());
        link.show(Event::PermissionGone { id: "late".into() });
        assert_eq!(link.answer("late", json!({})), Err(Error::NotWaiting));
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_without_answer_ends() {
        let (link, _events) = Link::new();
        let wait = Duration::from_secs(2);
        assert_eq!(link.request(json!({}), wait).await, Err(Error::Silent(wait)));
        assert!(lock(&link.requests).waiting.is_empty());
        let (reply, ()) = tokio::join!(link.request(json!({}), wait), async { link.end() });
        assert_eq!(reply, Err(Error::Gone));
        assert_eq!(link.request(json!({}), wait).await, Err(Error::Gone));
        assert_eq!(link.queue("m".into(), &json!({}), true), Err(Error::Gone));
    }
}
