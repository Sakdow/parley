//! The four tasks of a session. Reading never waits for the consumer of the events, so an answer of the program always
//! reaches the method that waits for it.

use super::link::{Link, Next, Waiting, context_request};
use crate::{Event, Exited, MessageState, coalesce::Coalescer, track::Step, track::Tracker, wire};
use group::Group;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    os::unix::process::ExitStatusExt as _,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStderr, ChildStdin, ChildStdout},
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, sleep_until, timeout},
};

const READ_BUFFER: usize = 64 * 1024;
/// A line with an image can be large. The memory goes back after it.
const KEPT_LINE: usize = 1024 * 1024;
const STDERR_TAIL: usize = 4 * 1024;
const SIGKILL: i32 = 9;
/// A command that outlives the process can hold its pipes open.
const DRAIN_WAIT: Duration = Duration::from_secs(1);

/// Claude Code sends this event one time for all the calls of a step, before the next step.
pub(super) const BETWEEN_EVENT: &str = "PostToolBatch";

/// Why the process did not start.
type Refusal = Option<(String, String)>;

pub(super) async fn write(mut stdin: ChildStdin, link: Arc<Link>) {
    loop {
        match link.next() {
            Next::Line(line) => {
                if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    return;
                }
            }
            Next::Nothing => link.wake.notified().await,
            Next::End => return,
        }
    }
}

/// `unanswered` is what Claude reads between two steps while a message of the user has no answer.
pub(super) async fn read(stdout: ChildStdout, cwd: PathBuf, link: Arc<Link>, unanswered: Option<String>) -> Refusal {
    let mut reader = BufReader::with_capacity(READ_BUFFER, stdout);
    let (mut tracker, mut line, mut refusal) = (Tracker::default(), Vec::new(), None);
    loop {
        line.clear();
        line.shrink_to(KEPT_LINE);
        match reader.read_until(b'\n', &mut line).await {
            Ok(0) | Err(_) => return refusal,
            Ok(_) => {}
        }
        let found = wire::decode(&String::from_utf8_lossy(&line), &cwd);
        for step in found.into_iter().flat_map(|wire| tracker.apply(wire)).collect::<Vec<_>>() {
            match step {
                Step::Show(Event::Prompted { id, .. }) if link.is_mine(&id) => {}
                Step::Show(event) => {
                    match &event {
                        Event::Prompted { id, .. } => tracker.reads(id),
                        Event::Message { id, state: MessageState::Taken { .. } } if link.asks(id) => tracker.reads(id),
                        _ => {}
                    }
                    let measure = matches!(event, Event::Ready(_) | Event::TurnEnd(_));
                    link.show(event);
                    if measure {
                        let _ = link.ask(context_request(), Waiting::Fill);
                    }
                }
                Step::Reply { id, result } => match (link.take(&id), result) {
                    (Some(Waiting::Caller(caller)), result) => {
                        let _ = caller.send(result);
                    }
                    (Some(Waiting::Start), Ok(reply)) => link.show(wire::started(&reply)),
                    (Some(Waiting::Fill), Ok(reply)) => {
                        if let Some(fill) = tracker.fill(&reply) {
                            link.show(Event::ContextFill(fill));
                        }
                    }
                    (Some(Waiting::Start | Waiting::Fill), Err(reason)) => {
                        tracing::warn!(reason, "Claude Code refused a request");
                    }
                    (None, _) => {}
                },
                Step::Between { id, unanswered: is_unanswered } => {
                    let note = unanswered.as_ref().filter(|_| is_unanswered);
                    let _ = link.reply(&id, note.map_or_else(|| json!({}), |note| between(note)));
                }
                Step::Refuse { id, kind } => {
                    let _ = match kind.as_str() {
                        // The program says that an unknown dialog must have no answer.
                        "request_user_dialog" => Ok(()),
                        "elicitation" => link.reply(&id, json!({"action": "decline"})),
                        _ => link.refuse(&id, "This client does not handle the request."),
                    };
                }
                Step::Refused { cause, text } => refusal = Some((cause, text)),
            }
        }
    }
}

fn between(note: &str) -> Value {
    json!({"hookSpecificOutput": {"hookEventName": BETWEEN_EVENT, "additionalContext": note}})
}

pub(super) async fn supervise(
    mut child: Child,
    group: Option<Group>,
    mut read: JoinHandle<Refusal>,
    stderr: ChildStderr,
    link: Arc<Link>,
) {
    let tail = Arc::new(Mutex::new(Vec::new()));
    let mut errors = tokio::spawn(keep_tail(stderr, tail.clone()));
    let status = child.wait().await;
    let killed = status.as_ref().is_ok_and(|status| status.signal() == Some(SIGKILL)) && !link.is_stopping();
    let memory = group.and_then(|group| group.ended(killed));
    let refusal = match timeout(DRAIN_WAIT, &mut read).await {
        Ok(refusal) => refusal.unwrap_or_default(),
        Err(_) => {
            read.abort();
            None
        }
    };
    if timeout(DRAIN_WAIT, &mut errors).await.is_err() {
        errors.abort();
    }
    let mut stderr = {
        let tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&tail).trim().to_owned()
    };
    let (cause, text) = refusal.map_or((None, String::new()), |(cause, text)| (Some(cause), text));
    if stderr.is_empty() {
        stderr = text;
    }
    let code = status.ok().and_then(|status| status.code());
    tracing::info!(code, cause, memory = memory.is_some(), "Claude Code ended");
    link.end();
    link.show(Event::Exited(Exited { code, stderr, cause, memory }));
}

async fn keep_tail(mut stderr: ChildStderr, tail: Arc<Mutex<Vec<u8>>>) {
    let mut piece = [0; 1024];
    while let Ok(read @ 1..) = stderr.read(&mut piece).await {
        let mut tail = tail.lock().unwrap_or_else(PoisonError::into_inner);
        tail.extend_from_slice(&piece[..read]);
        let extra = tail.len().saturating_sub(STDERR_TAIL);
        tail.drain(..extra);
    }
}

/// Merges the live text and gives the events to the consumer. A slow consumer gets longer pieces, never a lost event.
pub(super) async fn deliver(mut events: mpsc::UnboundedReceiver<Event>, consumer: mpsc::Sender<Event>) {
    let (mut live, mut queue) = (Coalescer::default(), VecDeque::new());
    let mut open = true;
    while open || !queue.is_empty() {
        let due = live.due();
        tokio::select! {
            event = events.recv(), if open => match event {
                Some(Event::TextDelta { text, parent }) => push(&mut queue, live.push(&text, parent, Instant::now())),
                Some(event) => {
                    if closes_text(&event) {
                        push(&mut queue, live.flush());
                    }
                    open = !matches!(event, Event::Exited(_));
                    queue.push_back(event);
                }
                None => open = false,
            },
            () = sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                push(&mut queue, live.tick(Instant::now()));
            }
            place = consumer.reserve(), if !queue.is_empty() => match (place, queue.pop_front()) {
                (Ok(place), Some(event)) => place.send(event),
                _ => queue.clear(),
            },
        }
    }
}

fn push(queue: &mut VecDeque<Event>, event: Option<Event>) {
    match (event, queue.back_mut()) {
        (Some(Event::TextDelta { text, parent }), Some(Event::TextDelta { text: before, parent: speaker }))
            if *speaker == parent =>
        {
            before.push_str(&text);
        }
        (Some(event), _) => queue.push_back(event),
        (None, _) => {}
    }
}

fn closes_text(event: &Event) -> bool {
    matches!(
        event,
        Event::Text { .. }
            | Event::Thinking { .. }
            | Event::ThinkingStart { .. }
            | Event::ToolDraft { .. }
            | Event::ToolStart(_)
            | Event::TurnEnd(_)
            | Event::Exited(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delta(text: &str) -> Event {
        Event::TextDelta { text: text.into(), parent: None }
    }

    #[tokio::test(start_paused = true)]
    async fn the_live_text_comes_by_pieces_and_before_its_block() {
        let (sender, receiver) = mpsc::unbounded_channel();
        let (out, mut consumer) = mpsc::channel(8);
        tokio::spawn(deliver(receiver, out));
        for text in ["a", "b", "c"] {
            sender.send(delta(text)).unwrap();
        }
        assert_eq!(consumer.recv().await, Some(delta("a")));
        let start = Instant::now();
        assert_eq!(consumer.recv().await, Some(delta("bc")));
        assert_eq!(start.elapsed(), crate::TEXT_EVERY);
        sender.send(delta("d")).unwrap();
        sender.send(Event::Text { text: "abcd".into(), parent: None }).unwrap();
        assert_eq!(consumer.recv().await, Some(delta("d")));
        assert!(matches!(consumer.recv().await, Some(Event::Text { .. })));
        sender.send(Event::Exited(Exited::default())).unwrap();
        assert!(matches!(consumer.recv().await, Some(Event::Exited(_))));
        assert_eq!(consumer.recv().await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_consumer_gets_one_long_piece() {
        let (sender, receiver) = mpsc::unbounded_channel();
        let (out, mut consumer) = mpsc::channel(1);
        tokio::spawn(deliver(receiver, out));
        for _ in 0..100 {
            sender.send(delta("x")).unwrap();
            tokio::time::sleep(crate::TEXT_EVERY).await;
        }
        let mut pieces = Vec::new();
        while let Ok(Some(Event::TextDelta { text, .. })) = timeout(Duration::from_secs(1), consumer.recv()).await {
            pieces.push(text.len());
        }
        assert_eq!(pieces, [1, 99]);
    }

    #[tokio::test]
    async fn a_consumer_that_left_blocks_nothing() {
        let (sender, receiver) = mpsc::unbounded_channel();
        let (out, consumer) = mpsc::channel(1);
        drop(consumer);
        let task = tokio::spawn(deliver(receiver, out));
        sender.send(delta("x")).unwrap();
        sender.send(Event::Exited(Exited::default())).unwrap();
        timeout(Duration::from_secs(5), task).await.unwrap().unwrap();
    }
}
