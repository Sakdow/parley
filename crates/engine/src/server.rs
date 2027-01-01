//! The local socket. Each client has one thread that reads and one thread that writes, so the order of its frames never
//! changes.

use crate::{Shared, Stop, brain, bridge, hub::ClientId, queries, services};
use interprocess::local_socket::{Listener, Stream, traits::Listener as _};
use protocol::{
    wire::{self, ClientKind, FromEngine, ToEngine, VERSION},
    *,
};
use std::{
    io::{self, Write as _},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Accepts the clients until the engine stops.
pub fn start(engine: Shared, listener: Listener) -> io::Result<JoinHandle<()>> {
    thread::Builder::new().name("accept".into()).spawn(move || {
        loop {
            let stream = listener.accept();
            if *engine.stop.borrow() == Stop::Now {
                return;
            }
            match stream {
                Ok(stream) => {
                    let engine = engine.clone();
                    let client = thread::Builder::new().name("client".into()).spawn(move || serve(&engine, stream));
                    if let Err(error) = client {
                        tracing::error!(code = "server.thread", %error, "A client has no thread");
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "a client did not connect");
                    // Without a pause, a lasting error such as "too many open files" uses all the processor.
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
    })
}

fn serve(engine: &Shared, stream: Stream) {
    let (mut reader, mut writer) = link::split(stream);
    let mut line = Vec::new();
    let Ok(Some(ToEngine::Hello { version, client })) = wire::read(&mut reader, &mut line) else { return };
    let welcome =
        FromEngine::Welcome { version: VERSION, engine: engine.options.build.clone(), pid: std::process::id() };
    if wire::write(&mut writer, &welcome).is_err() {
        return;
    }
    if version != VERSION {
        return serve_other(engine, client, &mut reader, &mut line);
    }
    let (id, outbox) = engine.hub.add(client);
    let writes = thread::Builder::new().name("client-out".into()).spawn(move || {
        let mut buffer = Vec::new();
        while outbox.fill(&mut buffer) && writer.write_all(&buffer).is_ok() {}
    });
    tracing::debug!(client = id, kind = ?client, "a client arrived");
    while let Some(frame) = next(&mut reader, &mut line) {
        take(engine, id, frame);
    }
    let lost = engine.hub.remove(id);
    engine.calls.leave(id);
    // A window leaves this engine for the next one during a handover.
    if lost && *engine.stop.borrow() == Stop::No {
        window_lost(engine);
    }
    if client == ClientKind::Window {
        tracing::info!(client = id, left = engine.hub.windows(), "a window left");
    }
    if let Ok(writes) = writes {
        let _ = writes.join();
    }
}

/// A client of another version. The window that takes the data counts as a window until this engine ends. Only these two
/// frames have the same form in each version.
fn serve_other(engine: &Shared, client: ClientKind, reader: &mut link::Reader, line: &mut Vec<u8>) {
    let (id, _) = engine.hub.add(client);
    while let Ok(Some(frame)) = wire::read(reader, line) {
        if matches!(frame, ToEngine::Shutdown { .. } | ToEngine::Windows { .. }) {
            take(engine, id, frame);
        }
    }
    engine.hub.remove(id);
}

/// A window waits for this answer, so a slow one is an error of the app. A debug build is slow everywhere. The time of
/// the network is not the app's: an answer of the forge, or a network that does not answer.
fn slow_answer(engine: &Shared, query: &'static str, network: bool, took: Duration) {
    let limit = u64::from(engine.state().settings.slow.answer_ms);
    let took_ms = took.as_millis() as u64;
    if !cfg!(debug_assertions) && !network && limit > 0 && took_ms > limit {
        tracing::error!(code = "engine.slow_answer", part = query, took_ms, limit, "A query took too long");
    }
}

/// The crash file of the window tells why it stopped. Without one, the system stopped it.
fn window_lost(engine: &Shared) {
    let crashes = trace::take_crashes(&engine.options.folder);
    if crashes.is_empty() {
        tracing::error!(code = "window.lost", "A window stopped with no report of a crash");
    }
    crashes.into_iter().for_each(|report| crate::report_fault(engine, report));
}

/// The next frame that this version understands. `None` when the client is gone.
fn next(reader: &mut link::Reader, line: &mut Vec<u8>) -> Option<ToEngine> {
    loop {
        match wire::read(reader, line) {
            Ok(frame) => return frame,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                tracing::error!(code = "server.frame", %error, "A frame of a client is not readable");
            }
            Err(_) => return None,
        }
    }
}

fn take(engine: &Shared, client: ClientId, frame: ToEngine) {
    match frame {
        ToEngine::Hello { .. } => {}
        ToEngine::Follow { seq } => engine.brain.follow(client, seq),
        ToEngine::Command { id, command } => run(engine, client, id, command),
        ToEngine::Query { id, query } if brain::is_read(&query) => {
            let hub = engine.hub.clone();
            engine.brain.read(query, move |result| hub.send(client, &FromEngine::Reply { id, result }));
        }
        ToEngine::Query { id, query } => {
            let engine = engine.clone();
            engine.tasks.clone().spawn(async move {
                let (name, remote, start) = (queries::kind(&query), queries::is_remote(&query), Instant::now());
                let result = queries::answer(&engine, query).await;
                let offline = matches!(&result, Err(refusal) if refusal.code == RefusalCode::Offline);
                slow_answer(&engine, name, remote || offline, start.elapsed());
                engine.hub.send(client, &FromEngine::Reply { id, result });
            });
        }
        ToEngine::Bridge { id, thread, call } => {
            engine.tasks.spawn(bridge::call(engine.clone(), client, id, thread, call));
        }
        ToEngine::Focus { active } => engine.hub.focus(client, active),
        ToEngine::Windows { count } => engine.hub.set_windows(client, count),
        ToEngine::Memory { memory } => engine.hub.set_memory(client, memory),
        ToEngine::Shutdown { when_idle, by } => engine.ask_shutdown(when_idle, by),
    }
}

fn run(engine: &Shared, client: ClientId, id: CommandId, command: Command) {
    if services::takes(&command) {
        let engine = engine.clone();
        engine.tasks.clone().spawn(async move {
            let result = services::run(&engine, command).await;
            engine.hub.send(client, &FromEngine::Ack { id, result });
        });
        return;
    }
    let hub = engine.hub.clone();
    engine.brain.command(id.clone(), command, move |result| hub.send(client, &FromEngine::Ack { id, result }));
}
