//! The two engines that a window can have: the real one behind a socket, and the one of the demo.

use crate::client::{self, Failure, Incoming, Link};
use demo::Demo;
use gpui_kit::{App, Global, Task};
use link::Event;
use protocol::{Process, wire::ToEngine};
use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

/// The step of the clock of the demo. Two steps fit in a frame at 60 Hz.
const STEP: Duration = Duration::from_millis(8);
/// The longest wait for the last frames when the app quits. The engine reads the count of windows from them.
const LAST_FRAMES: Duration = Duration::from_millis(80);

/// The lines of the log that a window shows when the engine does not start.
const LOG_LINES: usize = 12;

pub fn engine(folder: PathBuf, program: PathBuf, cx: &mut App) -> Link {
    let (sender, input) = async_channel::unbounded();
    let logs = folder.clone();
    let frames = link::keep(folder, program, client::greeting, move |event| {
        let incoming = match event {
            Event::Connected => Incoming::Connected,
            Event::Lost => Incoming::Lost,
            Event::Failed { why, rests } => {
                let log = if rests { trace::tail(&logs, Process::Engine, LOG_LINES) } else { Vec::new() };
                Incoming::Failed(Failure { why, log, rests })
            }
            Event::Handover { build } => Incoming::Handover(build),
            Event::Elsewhere { build } => Incoming::Elsewhere(build),
            Event::WentBack { version } => Incoming::WentBack(version),
            Event::Frame(frame) => Incoming::Frame(frame),
        };
        let _ = sender.try_send(incoming);
    });
    let (last, claim) = (frames.clone(), frames.clone());
    cx.on_app_quit(move |_| {
        last.send(ToEngine::Windows { count: 0 });
        if !last.settle(LAST_FRAMES) {
            tracing::warn!("the engine did not get the last frames, so it keeps the work");
        }
        async {}
    })
    .detach();
    Link { out: Box::new(move |frame| frames.send(frame)), input, claim: Box::new(move || claim.claim()) }
}

struct Clock(#[expect(dead_code, reason = "the task stops when it is dropped")] Task<()>);
impl Global for Clock {}

pub fn demo(mut demo: Demo, cx: &mut App) -> Link {
    let (sender, input) = async_channel::unbounded();
    let _ = sender.try_send(Incoming::Connected);
    for answer in client::greeting().into_iter().flat_map(|frame| demo.handle(frame)) {
        let _ = sender.try_send(Incoming::Frame(Box::new(answer)));
    }
    let demo = Rc::new(RefCell::new(demo));
    let clock = cx.spawn({
        let (demo, sender) = (demo.clone(), sender.clone());
        async move |cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                let frames = demo.borrow_mut().tick(STEP);
                for frame in frames {
                    let _ = sender.try_send(Incoming::Frame(Box::new(frame)));
                }
            }
        }
    });
    cx.set_global(Clock(clock));
    let out = move |frame: ToEngine| {
        for answer in demo.borrow_mut().handle(frame) {
            let _ = sender.try_send(Incoming::Frame(Box::new(answer)));
        }
    };
    Link { out: Box::new(out), input, claim: Box::new(|| {}) }
}
