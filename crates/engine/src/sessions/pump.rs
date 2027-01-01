//! Turns what a `claude` process says into facts and live text.

use super::{Sent, Slot, alone};
use crate::{Shared, blocking, brief, login, not_found, prompt};
use claude::{Answer, Event, MessageState, Ready, TurnEnd};
use context::{Session as Started, SessionServer};
use core_logic::{AgentFact, Fact, SessionFacts};
use protocol::*;
use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};
use store::limits::BLOB_HEAD_BYTES;
use tokio::sync::mpsc::Receiver;

/// What Claude Code says when it does not have the conversation to resume.
const NO_CONVERSATION: &str = "resume_target_not_found";
/// The notice of a compaction. Claude has only a summary of the messages before it.
const COMPACTED: &str = "compact_boundary";

pub async fn run(engine: Shared, slot: Arc<Slot>, quiet: Arc<AtomicBool>, mut events: Receiver<Event>) {
    while let Some(event) = events.recv().await {
        if quiet.load(Ordering::Relaxed) {
            continue;
        }
        if slot.inner().private.is_some() {
            if let Some(event) = private(&slot, event) {
                handle(&engine, &slot, event).await;
            }
        } else {
            handle(&engine, &slot, event).await;
        }
    }
}

/// Keeps the events of a question of the app out of the thread. It gives back the ones that count for all.
fn private(slot: &Slot, event: Event) -> Option<Event> {
    let mut inner = slot.inner();
    match event {
        Event::Text { text, parent: None } => {
            if let Some(private) = &mut inner.private {
                private.text.push_str(&text);
            }
            None
        }
        Event::Permission(permission) => {
            if let Some(running) = &inner.running {
                let _ = running.session.answer_permission(&permission.id, Answer::deny("Answer with text only."));
            }
            None
        }
        Event::TurnEnd(end) => {
            inner.working = false;
            if let Some(private) = inner.private.take() {
                let _ = private.done.send(end.error.map_or(Ok(private.text), Err));
            }
            None
        }
        Event::Exited(exited) => {
            if let Some(private) = inner.private.take() {
                let _ = private.done.send(Err(exited.stderr.clone()));
            }
            Some(Event::Exited(exited))
        }
        Event::TurnStart { .. } => {
            inner.working = true;
            None
        }
        Event::Ready(_) | Event::Limits(_) | Event::ContextFill(_) | Event::Background { .. } => Some(event),
        Event::Notice { ref kind, .. } if kind == COMPACTED => Some(event),
        _ => None,
    }
}

fn started(engine: &Shared, version: &str, models: Vec<ClaudeModel>) {
    tracing::debug!(version, "the process answers");
    engine.show_models(models);
}

async fn handle(engine: &Shared, slot: &Arc<Slot>, event: Event) {
    let tell = |fact| slot.tell(engine, fact);
    match event {
        Event::Started { version, models, .. } => started(engine, &version, models),
        Event::Ready(ready) => self::ready(engine, slot, *ready),
        Event::TurnStart { messages } => {
            slot.inner().working = true;
            if messages.is_empty() {
                tell(AgentFact::Woke);
            }
            for id in messages {
                slot.take(engine, &id, None).await;
            }
        }
        Event::Prompted { id, text } => prompted(engine, slot, id, text).await,
        Event::Bridge { state, detail } => bridge(engine, slot, &state, detail),
        Event::Message { id, state: MessageState::Taken { after } } => slot.take(engine, &id, after).await,
        Event::Message { id, state: MessageState::Cancelled } => slot.cancel(engine, &id),
        Event::ToolDraft { name, parent: None, .. } => tell(AgentFact::Draft { tool: name }),
        Event::Message { .. } | Event::ToolDraft { .. } | Event::ThinkingStart { .. } => {}
        Event::TextDelta { text, parent: None } => {
            slot.inner().draft.push_str(&text);
            if let Some(turn) = turn_now(engine, slot) {
                engine.brain.live(Live::Text { thread: slot.thread.clone(), turn, text });
            }
        }
        Event::Text { text, parent: None } => {
            let turn = turn_now(engine, slot);
            slot.inner().draft.clear();
            tell(AgentFact::Text { text, parent: None });
            if let Some(turn) = turn {
                engine.brain.live(Live::TextDone { thread: slot.thread.clone(), turn });
            }
        }
        Event::Thinking { text, parent } if !text.trim().is_empty() => tell(AgentFact::Thinking { text, parent }),
        // A subagent has no live text: its finished blocks are enough to read it.
        Event::Text { text, parent: Some(parent) } => tell(AgentFact::Text { text, parent: Some(parent) }),
        Event::TextDelta { .. } | Event::Thinking { .. } => {}
        Event::ToolStart(start) => {
            let cause = {
                let mut inner = slot.inner();
                inner.tracker.tool(&start.name);
                (start.verb == ToolVerb::Skill).then(|| inner.tracker.skill(&start.target))
            };
            let call = start.call.clone();
            tell(AgentFact::ToolStart {
                call: start.call,
                name: start.name,
                verb: start.verb,
                target: start.target,
                input: start.input,
                parent: start.parent,
            });
            if let Some(Cause::Named { by }) = cause {
                tell(AgentFact::SkillCause { call, cause: by });
            }
        }
        Event::ToolEnd(end) => {
            let output = keep(engine, end.output, end.images).await;
            tell(AgentFact::ToolEnd { call: end.call, output, state: end.state });
        }
        Event::Task { call, task } => tell(AgentFact::Task { call, task }),
        Event::Backgrounded { call } => tell(AgentFact::Backgrounded { call }),
        Event::Hook { event } => tell(AgentFact::Hook { event }),
        Event::TaskEnd { call, state, summary } => {
            tell(AgentFact::TaskEnd { call, state, summary: Blob::inline(summary) });
        }
        Event::Permission(permission) => {
            slot.inner().asks.insert(permission.call.clone(), permission.id);
            tell(AgentFact::Permission {
                call: permission.call,
                tool: permission.tool,
                verb: permission.verb,
                target: permission.target,
                input: permission.input,
                rule: permission.rule,
            });
        }
        Event::PermissionGone { id } => {
            let mut inner = slot.inner();
            let call = inner.asks.iter().find(|(_, ask)| **ask == id).map(|(call, _)| call.clone());
            if let Some(call) = call {
                inner.asks.remove(&call);
                tell(AgentFact::PermissionWithdrawn { call });
            }
        }
        Event::TurnEnd(end) => turn_ended(engine, slot, *end).await,
        Event::Limits(limits) => limits_changed(engine, limits),
        Event::ContextFill(fill) => tell(AgentFact::Fill(fill)),
        Event::Background { tasks } => {
            let mut inner = slot.inner();
            inner.background = !tasks.is_empty();
            inner.tasks = tasks;
            inner.last_used = Instant::now();
        }
        Event::Notice { kind, .. } if kind == COMPACTED => compacted(engine, slot).await,
        Event::Notice { kind, text } => notice(engine, slot, &kind, text),
        Event::Unknown { kind, json } => tell(AgentFact::Unknown { kind, json }),
        Event::Exited(exited) => ended(engine, slot, exited).await,
    }
}

async fn turn_ended(engine: &Shared, slot: &Arc<Slot>, end: TurnEnd) {
    unfinished(engine, slot);
    let (is_asked, ended): (bool, Vec<Sent>) = {
        let mut inner = slot.inner();
        inner.working = false;
        inner.weighed = false;
        inner.current = None;
        inner.last_used = Instant::now();
        let ended = inner.sent.extract_if(.., |sent| end.messages.contains(&sent.id)).collect();
        (inner.stopping, ended)
    };
    if end.reply.is_none() && !end.interrupted {
        unknown_command(engine, slot, ended).await;
    }
    let alone = end.alone && end.messages.is_empty();
    let (usage, error, reply) = (end.usage, end.error, end.reply);
    login::heard(engine, error.as_deref(), !end.interrupted && reply.is_some());
    let is_limited = error.as_deref() == Some(LIMIT_REACHED);
    // The limit can end the turn before Claude Code reads the stop of the user.
    let stopped = end.interrupted || is_limited && is_asked;
    slot.tell(engine, AgentFact::TurnEnd { usage, stopped, error, alone, reply });
    after_turn(engine, slot, is_limited);
}

/// A thread that the plan stopped learns when it can go on. The refusal does not always say it, and the usage does.
fn after_turn(engine: &Shared, slot: &Arc<Slot>, is_limited: bool) {
    let waits = is_limited && !tell_wait(engine, slot);
    slot.save_tracker();
    let (engine, slot) = (engine.clone(), slot.clone());
    tokio::spawn(async move {
        alone::refresh_limits(engine.clone()).await;
        if waits {
            tell_wait(&engine, &slot);
        }
    });
}

fn tell_wait(engine: &Shared, slot: &Slot) -> bool {
    let until = engine.known.limits().and_then(|limits| limits.waits_until(Timestamp::now()));
    if let Some(until) = until {
        slot.tell(engine, AgentFact::Limited { until });
    }
    until.is_some()
}

/// The event says that the credits start to pay, but not the amount.
fn limits_changed(engine: &Shared, limits: Limits) {
    if engine.show_limits(limits) {
        tokio::spawn(alone::refresh_limits(engine.clone()));
    }
}

fn ready(engine: &Shared, slot: &Arc<Slot>, ready: Ready) {
    let servers = ready
        .servers
        .iter()
        .map(|server| SessionServer { name: server.name.clone(), status: status_word(&server.status).into() });
    let session = Started { mcp_servers: servers.collect(), tools: ready.tools, skills: ready.skills };
    {
        let mut inner = slot.inner();
        inner.tracker.session(session);
        inner.lost = false;
    }
    let model = Some(ready.model).filter(|model| !model.is_empty());
    slot.tell(engine, AgentFact::Ready(SessionFacts { session: ready.session, model }));
}

/// A message of the Claude app gets its turn, which then goes as a message of the app.
async fn prompted(engine: &Shared, slot: &Slot, id: String, text: String) {
    let thread = slot.thread.clone();
    let fact = Fact::Agent { thread: thread.clone(), fact: AgentFact::Prompted { text } };
    if let Err(refusal) = engine.brain.told(fact).await {
        tracing::warn!(%refusal, "a message of the Claude app has no turn");
        return;
    }
    let waiting = |turn: &&Turn| {
        turn.thread == thread && turn.origin == Origin::Remote && turn.sent && turn.state == TurnState::Queued
    };
    let Some(turn) = engine.state().turns.values().filter(waiting).max_by_key(|turn| turn.index).cloned() else {
        return;
    };
    let was_taken = {
        let mut inner = slot.inner();
        let fills = prompt::clears(&turn);
        let read = fills.then(String::new);
        inner.sent.push(Sent { id: id.clone(), turn: turn.id, index: turn.index, taken: false, read, fills });
        inner.last_used = Instant::now();
        inner.unclaimed.remove(&id)
    };
    if let Some(after) = was_taken {
        slot.take(engine, &id, after).await;
    }
}

/// Claude Code answers itself to a command that it does not know, so Claude did not read what came with it.
async fn unknown_command(engine: &Shared, slot: &Slot, ended: Vec<Sent>) {
    for sent in ended {
        let Ok(turn) = engine.turn(&sent.turn) else { continue };
        if !prompt::is_command(&turn) || !prompt::takes_notes(&turn) {
            continue;
        }
        slot.inner().blank |= sent.fills;
        let (engine, thread) = (engine.clone(), slot.thread.clone());
        blocking(move || brief::forget_from(&engine, &thread, sent.index)).await;
    }
}

/// The subject is not whole in a summary, so the next message has it again.
async fn compacted(engine: &Shared, slot: &Slot) {
    slot.tell(engine, AgentFact::Compacted);
    {
        let mut inner = slot.inner();
        inner.tracker.compacted();
        // A message on its way can have only what changed.
        inner.sent.iter_mut().filter(|sent| sent.read.is_some()).for_each(|sent| sent.read = Some(String::new()));
    }
    let thread = slot.thread.clone();
    let last = match turn_now(engine, slot) {
        Some(turn) => engine.turn(&turn),
        None => {
            let turns = engine.readers.with(move |reader| reader.turns_before(&thread, u32::MAX, 1));
            turns.and_then(|turns| turns.into_iter().next().ok_or_else(|| not_found("the thread has no turn")))
        }
    };
    match last {
        Ok(turn) => slot.knows(engine, turn.index, String::new()).await,
        Err(refusal) => tracing::info!(%refusal, "a compaction without a turn"),
    }
}

fn bridge(engine: &Shared, slot: &Slot, state: &str, detail: Option<String>) {
    let remote = match state {
        "failed" => {
            Remote::Failed { error: detail.map_or_else(|| "The link failed".into(), |kind| kind.replace('_', " ")) }
        }
        "policy_disabled" => Remote::Failed { error: "Your organization turned Remote Control off".into() },
        _ => return,
    };
    slot.inner().remote = false;
    slot.tell(engine, AgentFact::Remote(remote));
}

fn turn_now(engine: &Shared, slot: &Slot) -> Option<TurnId> {
    let current = slot.inner().current.clone();
    current.or_else(|| engine.running_turn(&slot.thread).map(|turn| turn.id))
}

/// An image that the app does not keep leaves a mark in the text.
async fn keep(engine: &Shared, mut output: String, images: Vec<Vec<u8>>) -> Blob {
    let mut kept = Vec::new();
    for image in images {
        let blobs = engine.blobs.clone();
        let hash = blocking(move || blobs.keep_image(&image)).await.unwrap_or_else(|error| {
            tracing::error!(code = "session.image", %error, "An image of a tool was not written");
            None
        });
        match hash {
            Some(hash) => kept.push(hash),
            None if output.is_empty() => output.push_str(Blob::LOST_IMAGE),
            None => output.extend(["\n", Blob::LOST_IMAGE]),
        }
    }
    Blob { images: kept.into(), ..keep_text(engine, output).await }
}

async fn keep_text(engine: &Shared, output: String) -> Blob {
    if output.len() <= BLOB_HEAD_BYTES {
        return Blob::inline(output);
    }
    let blobs = engine.blobs.clone();
    let bytes = output.len() as u64;
    match blocking(move || blobs.keep(&output)).await {
        Ok(blob) => blob,
        Err(error) => {
            tracing::error!(code = "session.output", %error, "A long output was not written");
            Blob { bytes, cut: true, ..Blob::inline("") }
        }
    }
}

fn notice(engine: &Shared, slot: &Slot, kind: &str, text: String) {
    match kind {
        // The answer to a command such as `/cost`.
        "local_command_output" | "informational" => slot.tell(engine, AgentFact::Text { text, parent: None }),
        "api_retry" => tracing::info!(text, "Claude Code tries again"),
        "auth_status" => {
            tracing::error!(code = "session.auth", part = kind, thread = %slot.thread, "Claude Code asks for a login");
            engine.trouble(Some(slot.thread.clone()), Refusal::new(RefusalCode::NotConfigured, text));
        }
        // A hook or a setting of the project tells it. The fault, if there is one, is not in the app.
        "notification" => {
            tracing::warn!(part = kind, thread = %slot.thread, text, "Claude Code tells something");
            engine.trouble(Some(slot.thread.clone()), Refusal::new(RefusalCode::Failed, text));
        }
        _ => {
            tracing::error!(code = "session.notice", part = kind, thread = %slot.thread, "Claude Code tells a problem");
            engine.trouble(Some(slot.thread.clone()), Refusal::new(RefusalCode::Failed, text));
        }
    }
}

/// The turn is over in the middle of a text, and the user read what is there.
fn unfinished(engine: &Shared, slot: &Slot) {
    let text = std::mem::take(&mut slot.inner().draft);
    if text.trim().is_empty() {
        return;
    }
    let turn = turn_now(engine, slot);
    slot.tell(engine, AgentFact::Text { text, parent: None });
    if let Some(turn) = turn {
        engine.brain.live(Live::TextDone { thread: slot.thread.clone(), turn });
    }
}

async fn ended(engine: &Shared, slot: &Arc<Slot>, exited: claude::Exited) {
    unfinished(engine, slot);
    let (sent, stopping) = {
        let mut inner = slot.inner();
        inner.running = None;
        inner.asks.clear();
        inner.current = None;
        (inner.working, inner.background) = (false, false);
        inner.tasks.clear();
        (std::mem::take(&mut inner.sent), std::mem::take(&mut inner.stopping))
    };
    slot.save_tracker();
    if exited.cause.as_deref() == Some(NO_CONVERSATION) {
        {
            let mut inner = slot.inner();
            (inner.lost, inner.blank) = (true, true);
        }
        if let Some(first) = sent.iter().map(|sent| sent.index).min() {
            slot.knows(engine, first, String::new()).await;
        }
        let detail = "Claude Code does not have this conversation any more. It starts a new one";
        tracing::error!(code = "session.lost", "Claude Code lost the conversation of a thread");
        engine.trouble(Some(slot.thread.clone()), Refusal::new(RefusalCode::NotFound, detail));
        if !stopping {
            for sent in sent {
                tokio::spawn(again(engine.clone(), slot.thread.clone(), sent.turn));
            }
            return;
        }
    }
    let code = exited.code.filter(|_| !stopping);
    let detail = [exited.cause.unwrap_or_default(), exited.stderr].join("\n").trim().to_string();
    slot.tell(engine, AgentFact::Exited { code, detail, memory: exited.memory, stopped: stopping });
}

/// The type is written here because `prompt` starts a pump and a pump can call `prompt`.
fn again(engine: Shared, thread: ThreadId, turn: TurnId) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        if let Err(refusal) = engine.sessions.prompt(&engine, &thread, &turn).await {
            crate::effects::prompt_failed(&engine, &thread, &turn, &refusal).await;
        }
    })
}

fn status_word(status: &ServerStatus) -> &'static str {
    match status {
        ServerStatus::Connected => "connected",
        ServerStatus::Pending => "pending",
        ServerStatus::NeedsAuth => "needs-auth",
        ServerStatus::Failed { .. } => "failed",
        ServerStatus::Unknown => "unknown",
    }
}
