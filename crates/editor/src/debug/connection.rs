use crate::{limits::DEBUG_REQUEST, wire};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicI64, Ordering},
    },
};
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader},
    sync::{mpsc, oneshot},
};

type Answer = Result<Value, String>;

/// What an adapter sends without a question.
pub(super) enum News {
    Event { name: String, body: Value },
    Request { seq: i64, command: String, arguments: Value },
    Closed,
}

/// The client side of one stream of the debug adapter protocol.
pub(super) struct Connection {
    out: mpsc::UnboundedSender<Vec<u8>>,
    next: AtomicI64,
    /// `None` after the end of the stream.
    waiting: Mutex<Option<HashMap<i64, oneshot::Sender<Answer>>>>,
}

impl Connection {
    /// Reads and writes in the background. `news` gets the index with each message.
    pub fn open(
        reader: impl AsyncRead + Unpin + Send + 'static,
        writer: impl AsyncWrite + Unpin + Send + 'static,
        index: usize,
        news: mpsc::UnboundedSender<(usize, News)>,
    ) -> Arc<Self> {
        let (out, queue) = mpsc::unbounded_channel();
        tokio::spawn(wire::write_all(writer, queue));
        let connection = Arc::new(Self { out, next: AtomicI64::new(1), waiting: Mutex::new(Some(HashMap::new())) });
        // The reader ends with the stream, so it does not keep the writer alive.
        let weak = Arc::downgrade(&connection);
        tokio::spawn(async move {
            let mut reader = BufReader::new(reader);
            while let Ok(Some(message)) = wire::read(&mut reader).await {
                let Some(connection) = weak.upgrade() else { return };
                if let Some(item) = connection.receive(message)
                    && news.send((index, item)).is_err()
                {
                    return;
                }
            }
            if let Some(connection) = weak.upgrade() {
                *connection.waiting() = None;
            }
            let _ = news.send((index, News::Closed));
        });
        connection
    }

    /// Sends the question now. The future only waits.
    pub fn ask(&self, command: &str, arguments: Value) -> oneshot::Receiver<Answer> {
        let seq = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, answer) = oneshot::channel();
        if let Some(waiting) = self.waiting().as_mut() {
            waiting.insert(seq, sender);
            self.send(json!({"seq": seq, "type": "request", "command": command, "arguments": arguments}));
        }
        answer
    }

    pub async fn request(&self, command: &str, arguments: Value) -> Result<Value> {
        match tokio::time::timeout(DEBUG_REQUEST, self.ask(command, arguments)).await {
            Ok(Ok(Ok(body))) => Ok(body),
            Ok(Ok(Err(reason))) => Err(anyhow!("The debugger refused `{command}`. {reason}")),
            Ok(Err(_)) => bail!("The debugger stopped. Start it again."),
            Err(_) => bail!("The debugger did not answer `{command}` in {} s. Stop it.", DEBUG_REQUEST.as_secs()),
        }
    }

    pub fn respond(&self, request: i64, command: &str, error: Option<&str>) {
        let seq = self.next.fetch_add(1, Ordering::Relaxed);
        let mut answer = json!({
            "seq": seq, "type": "response", "request_seq": request, "command": command, "success": error.is_none(),
        });
        if let Some(error) = error {
            answer["message"] = json!(error);
        }
        self.send(answer);
    }

    fn receive(&self, mut message: Value) -> Option<News> {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        match message["type"].as_str()? {
            "event" => Some(News::Event { name: text(&message["event"]), body: message["body"].take() }),
            "request" => Some(News::Request {
                seq: message["seq"].as_i64()?,
                command: text(&message["command"]),
                arguments: message["arguments"].take(),
            }),
            "response" => {
                let sender = self.waiting().as_mut()?.remove(&message["request_seq"].as_i64()?)?;
                let body = message["body"].take();
                let _ = sender.send(if message["success"] == true { Ok(body) } else { Err(reason(&message, &body)) });
                None
            }
            _ => None,
        }
    }

    fn send(&self, message: Value) {
        let _ = self.out.send(wire::frame(&message));
    }

    fn waiting(&self) -> MutexGuard<'_, Option<HashMap<i64, oneshot::Sender<Answer>>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The long text of an error, with its variables, or the short one.
fn reason(message: &Value, body: &Value) -> String {
    let error = &body["error"];
    let Some(format) = error["format"].as_str() else {
        return message["message"].as_str().unwrap_or("It gave no reason.").to_owned();
    };
    let variables = error["variables"].as_object().into_iter().flatten();
    variables.fold(format.to_owned(), |text, (name, value)| {
        text.replace(&format!("{{{name}}}"), value.as_str().unwrap_or_default())
    })
}

#[cfg(test)]
mod test {
    use super::*;

    #[tokio::test]
    async fn pairs_answers_and_passes_the_events() {
        let (ours, theirs) = tokio::io::duplex(4096);
        let (reader, writer) = tokio::io::split(ours);
        let (sender, mut news) = mpsc::unbounded_channel();
        let connection = Connection::open(reader, writer, 3, sender);
        let (reader, mut writer) = tokio::io::split(theirs);
        let adapter = tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let mut reader = BufReader::new(reader);
            let question = wire::read(&mut reader).await.unwrap().unwrap();
            let event = json!({"seq": 1, "type": "event", "event": "output", "body": {"output": "hi"}});
            writer.write_all(&wire::frame(&event)).await.unwrap();
            let answer = json!({"type": "response", "request_seq": question["seq"], "success": false, "message": "short",
                "body": {"error": {"format": "no {thing}", "variables": {"thing": "thread"}}}});
            writer.write_all(&wire::frame(&answer)).await.unwrap();
        });
        let error = connection.request("threads", json!({})).await.unwrap_err();
        assert!(error.to_string().ends_with("no thread"));
        adapter.await.unwrap();
        assert!(matches!(news.recv().await, Some((3, News::Event { name, .. })) if name == "output"));
        assert!(matches!(news.recv().await, Some((3, News::Closed))));
        assert!(connection.request("threads", json!({})).await.unwrap_err().to_string().contains("stopped"));
    }
}
