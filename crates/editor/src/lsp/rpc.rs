use crate::wire;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicI64, Ordering},
    },
};
use tokio::sync::{mpsc, oneshot};

/// What a server answers when it refuses a request, or `None` when it stopped before the answer.
pub(super) type Answer = Result<Value, Option<Failure>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Failure {
    pub code: i64,
    pub message: String,
}

impl Failure {
    /// The document changed during the work, or the server gave up. The same question can work now.
    pub fn is_temporary(&self) -> bool {
        matches!(self.code, -32801 | -32802)
    }
}

/// The client side of JSON-RPC. The order of the calls is the order on the wire.
pub(super) struct Rpc {
    out: mpsc::UnboundedSender<Vec<u8>>,
    next: AtomicI64,
    /// `None` after the end of the server.
    waiting: Mutex<Option<HashMap<i64, oneshot::Sender<Answer>>>>,
}

impl Rpc {
    pub fn new() -> (Arc<Self>, mpsc::UnboundedReceiver<Vec<u8>>) {
        let (out, queue) = mpsc::unbounded_channel();
        (Arc::new(Self { out, next: AtomicI64::new(1), waiting: Mutex::new(Some(HashMap::new())) }), queue)
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn respond(&self, id: &Value, result: Result<Value, &str>) {
        self.send(match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(text) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": text}}),
        });
    }

    pub fn request(self: &Arc<Self>, method: &str, params: Value) -> Pending {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, answer) = oneshot::channel();
        if let Some(waiting) = self.waiting().as_mut() {
            waiting.insert(id, sender);
            let mut message = json!({"jsonrpc": "2.0", "id": id, "method": method});
            if !params.is_null() {
                message["params"] = params;
            }
            self.send(message);
        }
        Pending { rpc: self.clone(), id, answer, done: false }
    }

    /// Gives the answer of the server to the request that waits for it.
    pub fn settle(&self, message: &mut Value) {
        let Some(id) = message["id"].as_i64() else { return };
        let Some(sender) = self.waiting().as_mut().and_then(|waiting| waiting.remove(&id)) else { return };
        let answer = match message.get("error").filter(|error| !error.is_null()) {
            Some(error) => Err(Some(Failure {
                code: error["code"].as_i64().unwrap_or_default(),
                message: error["message"].as_str().unwrap_or("unknown error").to_owned(),
            })),
            None => Ok(message["result"].take()),
        };
        let _ = sender.send(answer);
    }

    /// All the requests that wait get `Err(None)`, and the next ones too.
    pub fn close(&self) {
        *self.waiting() = None;
    }

    fn send(&self, message: Value) {
        let _ = self.out.send(wire::frame(&message));
    }

    fn waiting(&self) -> MutexGuard<'_, Option<HashMap<i64, oneshot::Sender<Answer>>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A request on its way. A drop before the answer cancels it on the server.
pub(super) struct Pending {
    rpc: Arc<Rpc>,
    id: i64,
    answer: oneshot::Receiver<Answer>,
    done: bool,
}

impl Pending {
    pub async fn wait(mut self) -> Answer {
        let answer = (&mut self.answer).await.unwrap_or(Err(None));
        self.done = true;
        answer
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let waited = self.rpc.waiting().as_mut().and_then(|waiting| waiting.remove(&self.id)).is_some();
        if waited {
            self.rpc.notify("$/cancelRequest", json!({"id": self.id}));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    async fn sent(queue: &mut mpsc::UnboundedReceiver<Vec<u8>>) -> Value {
        wire::read(&mut queue.recv().await.unwrap().as_slice()).await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn pairs_the_answers_with_the_requests() {
        let (rpc, mut queue) = Rpc::new();
        let (first, second) = (rpc.request("a", Value::Null), rpc.request("b", json!({"x": 1})));
        assert_eq!(sent(&mut queue).await, json!({"jsonrpc": "2.0", "id": 1, "method": "a"}));
        assert_eq!(sent(&mut queue).await["params"]["x"], 1);
        rpc.settle(&mut json!({"id": 2, "result": "two"}));
        rpc.settle(&mut json!({"id": 1, "error": {"code": -32801, "message": "modified"}}));
        assert_eq!(second.wait().await, Ok(json!("two")));
        assert!(first.wait().await.unwrap_err().unwrap().is_temporary());
    }

    #[tokio::test]
    async fn a_dropped_request_is_cancelled_once() {
        let (rpc, mut queue) = Rpc::new();
        drop(rpc.request("slow", Value::Null));
        sent(&mut queue).await;
        assert_eq!(sent(&mut queue).await, json!({"jsonrpc": "2.0", "method": "$/cancelRequest", "params": {"id": 1}}));
        rpc.settle(&mut json!({"id": 1, "result": 1}));
        assert!(queue.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_closed_connection_answers_at_once() {
        let (rpc, _queue) = Rpc::new();
        let before = rpc.request("a", Value::Null);
        rpc.close();
        assert_eq!(before.wait().await, Err(None));
        assert_eq!(rpc.request("b", Value::Null).wait().await, Err(None));
    }
}
