//! What happens to the whole window: a new version that comes, and an engine that stops.

use super::{Page, Screen, settings::installed};
use crate::{
    client::{Ask as _, Failure, Incoming},
    go::Section,
};
use demo::{Demo, NOW};
use protocol::{AppUpdate, Change, Live, ThreadStatus, Timestamp, UpdateState, UpdateStep, wire::FromEngine};
use stage::Stage;
use std::time::Duration;

const PAUSE: Duration = Duration::from_millis(60);
/// The line of the engine comes after a moment without an answer.
const MISSED: Duration = Duration::from_millis(700);
/// The button of a new version takes no click before.
const FRESH: Duration = Duration::from_millis(400);
const VERSION: &str = "2026.12.20.8";
const NO_ANSWER: &str = "The server of the releases does not answer";

pub fn all() -> Vec<Screen> {
    let screen =
        |name, page: fn() -> Page, steps: fn(&mut Stage)| Screen { steps, ..Screen::new(name, page, Vec::new()) };
    let thread: fn() -> Page = || Page::Thread("th_bug".into());
    let about: fn() -> Page = || Page::Settings(Section::About);
    let offered = |name, page| Screen { scene: by_hand, ..screen(name, page, |stage| runs(stage, offer(), None)) };
    vec![
        offered("update-offered", thread),
        screen("update-downloading", thread, |stage| runs(stage, running(HALF), None)),
        screen("update-checking", thread, |stage| runs(stage, running(UpdateStep::Checking), None)),
        screen("update-installing", thread, |stage| runs(stage, running(UpdateStep::Installing), None)),
        screen("update-ready", thread, ready),
        screen("update-waits", thread, |stage| {
            waits(stage);
            stage.click("update-pending");
            stage.wait(PAUSE);
        }),
        offered("settings-about-offered", about),
        screen("settings-about-running", about, |stage| runs(stage, running(HALF), None)),
        screen("settings-about-ready", about, ready),
        screen("settings-about-waits", about, waits),
        screen("settings-about-failed", about, |stage| runs(stage, UpdateState::None, Some(NO_ANSWER))),
        screen("engine-stopped", thread, stops),
        screen("engine-back", thread, |stage| {
            stops(stage);
            comes_back(stage, 0);
        }),
        screen("engine-back-cut", thread, |stage| {
            stops(stage);
            comes_back(stage, 2);
        }),
        screen("engine-down", thread, |stage| does_not_start(stage, LOG)),
        screen(
            "engine-down-long",
            || Page::Work,
            |stage| {
                does_not_start(stage, &[LONG_LINE; 12]);
            },
        ),
    ]
}

const HALF: UpdateStep = UpdateStep::Downloading { percent: Some(42) };

fn offer() -> UpdateState {
    UpdateState::Offered { version: VERSION.into() }
}

fn running(step: UpdateStep) -> UpdateState {
    UpdateState::Running { version: VERSION.into(), step }
}

/// The user turned the automatic updates off.
fn by_hand() -> Demo {
    let mut demo = Demo::new();
    let mut settings = super::settings_of(&mut demo);
    settings.update.automatic = false;
    demo.put(Change::Settings(settings.into()));
    demo.twist.release = Some(VERSION.into());
    demo
}

fn runs(stage: &mut Stage, state: UpdateState, failed: Option<&str>) {
    installed(stage);
    let update = AppUpdate { state, failed: failed.map(Into::into), looked_at: Some(NOW) };
    hears(stage, [Incoming::Frame(Box::new(FromEngine::Live(Live::Update(update))))]);
}

fn ready(stage: &mut Stage) {
    runs(stage, UpdateState::Ready { version: VERSION.into() }, None);
}

/// Claude works in the demo, so a restart waits for it.
fn waits(stage: &mut Stage) {
    ready(stage);
    stage.wait(FRESH);
    stage.click("update-restart");
    stage.wait(PAUSE);
}

const LOG: &[&str] = &[
    "The engine starts",
    "The database has the version 41",
    "Two programs cannot write in the database together, and another one holds it",
    "The engine ends",
];
const LONG_LINE: &str = "A_line_without_a_space_that_goes_on_and_on_and_on_until_it_is_longer_than_the_widest_window_that_a_screen_can_show_and_then_a_little_more";

fn hears(stage: &mut Stage, incoming: impl IntoIterator<Item = Incoming>) {
    let incoming = incoming.into_iter().collect();
    stage.update(|cx| cx.client().update(cx, |client, cx| client.receive(incoming, cx)));
    stage.wait(PAUSE);
}

fn stops(stage: &mut Stage) {
    hears(stage, [Incoming::Lost]);
    stage.wait(MISSED);
}

/// The stop cut the turns of the first `cut` threads.
fn comes_back(stage: &mut Stage, cut: usize) {
    let threads = stage.update(|cx| cx.replica().threads.values().take(cut).cloned().collect::<Vec<_>>());
    let changes = threads.into_iter().map(|mut thread| {
        thread.status = ThreadStatus::Interrupted { at: NOW };
        Change::Thread(thread)
    });
    let frame = FromEngine::Changes { seq: u64::MAX, changes: changes.collect() };
    hears(stage, [Incoming::Frame(Box::new(frame)), Incoming::Connected]);
}

fn does_not_start(stage: &mut Stage, log: &[&str]) {
    let said = |(at, text): (usize, &&str)| trace::Said {
        at: Timestamp(NOW.0 + 1_000 * at as i64),
        level: if at == 2 { "ERROR" } else { "INFO" }.into(),
        text: (*text).into(),
    };
    let failure = Failure {
        why: "The database is locked by another program".into(),
        log: log.iter().enumerate().map(said).collect(),
        rests: true,
    };
    hears(stage, [Incoming::Failed(failure), Incoming::Lost]);
    stage.wait(MISSED);
}
