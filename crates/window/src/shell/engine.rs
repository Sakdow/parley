//! The line over the page while the engine does not answer. An engine that comes back at once shows nothing. One that
//! does not start turns the line into a card, with the reason and what the user can do.

use super::Shell;
use crate::{
    client::{Ask as _, Connection, Failure},
    words,
};
use protocol::Timestamp;
use std::time::{Duration, Instant};
use ui::prelude::*;

/// Most of the stops end before the user has to know.
const PATIENCE: Duration = Duration::from_millis(420);
const SLIDES: Duration = Duration::from_millis(200);
/// How long the good news stays, and how long when some tasks wait for the user.
const STAYS: Duration = Duration::from_millis(2_300);
const STAYS_LONG: Duration = Duration::from_secs(8);

#[derive(Default)]
pub(super) struct EngineNews {
    stand: Option<EngineStand>,
    /// When the engine stopped.
    stopped_at: Option<Timestamp>,
    /// When the line came, and when it started to go.
    came: Option<Instant>,
    leaves: Option<Instant>,
    next: Option<Task<()>>,
}

impl Shell {
    pub(super) fn hear_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = cx.client();
        let client = client.read(cx);
        let (stop, is_ready) = (client.stop.clone(), client.connection == Connection::Ready);
        let Some(stop) = stop else {
            return match self.engine.stand {
                Some(EngineStand::Back) => {}
                Some(_) if is_ready => self.engine_stands(EngineStand::Back, window, cx),
                _ => self.engine = EngineNews::default(),
            };
        };
        self.engine.stopped_at = Some(stop.since);
        let is_down = stop.failure.is_some_and(|failure| failure.rests);
        match self.engine.stand {
            _ if is_down => self.engine_stands(EngineStand::Down, window, cx),
            Some(EngineStand::Stopped) => {}
            Some(_) => self.engine_stands(EngineStand::Stopped, window, cx),
            None if self.engine.next.is_none() => {
                self.engine_after(PATIENCE, window, cx, |this, window, cx| {
                    this.engine_stands(EngineStand::Stopped, window, cx);
                });
            }
            None => {}
        }
    }

    fn engine_stands(&mut self, stand: EngineStand, window: &mut Window, cx: &mut Context<Self>) {
        let news = &mut self.engine;
        if news.stand.is_none() {
            news.came = Some(cx.background_executor().now());
        }
        (news.stand, news.leaves, news.next) = (Some(stand), None, None);
        if stand == EngineStand::Back {
            let stays = if self.cut_tasks(cx) > 0 { STAYS_LONG } else { STAYS };
            self.engine_after(stays, window, cx, |this, window, cx| {
                this.engine.leaves = Some(cx.background_executor().now());
                let slides = if motion::is_still(cx) { Duration::ZERO } else { SLIDES };
                this.engine_after(slides, window, cx, |this, _, _| this.engine = EngineNews::default());
            });
        }
        cx.notify();
    }

    /// The state after the stop is here, so the good news knows the tasks that wait for the user.
    pub(super) fn count_cut_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine.stand == Some(EngineStand::Back) {
            self.engine_stands(EngineStand::Back, window, cx);
        }
    }

    fn engine_after(
        &mut self,
        wait: Duration,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let timer = cx.background_executor().timer(wait);
        self.engine.next = Some(cx.spawn_in(window, async move |this, cx| {
            timer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                then(this, window, cx);
                cx.notify();
            });
        }));
    }

    /// The tasks that this stop cut.
    fn cut_tasks(&self, cx: &App) -> usize {
        self.engine.stopped_at.map_or(0, |at| cx.replica().cut_since(at))
    }

    /// `round` is true when the left corner of the page is round.
    pub(super) fn engine_line(&self, round: bool, window: &mut Window, cx: &App) -> Option<AnyElement> {
        let stand = self.engine.stand?;
        // This window goes once the new version is on the screen, and its engine goes first.
        if crate::update::restarting(cx) {
            return None;
        }
        let now = cx.background_executor().now();
        let done = |since: Option<Instant>| {
            let gone = since.filter(|_| !motion::is_still(cx)).map(|since| now.duration_since(since));
            gone.map_or(1., |gone| (gone.as_secs_f32() / SLIDES.as_secs_f32()).min(1.))
        };
        let came = done(self.engine.came);
        let left = self.engine.leaves.map_or(0., |at| done(Some(at)));
        if came < 1. || (left > 0. && left < 1.) {
            window.request_animation_frame();
        }
        let part = motion::ease_out(came).min(1. - motion::ease_out(left));
        let line = match stand {
            EngineStand::Stopped => {
                EngineLine::new(stand, "The engine stopped", "Your work is saved. It starts again by itself")
            }
            EngineStand::Back => {
                let detail = match self.cut_tasks(cx) {
                    0 => "Your work is as you left it".to_string(),
                    1 => "1 task stopped. Resume it in its thread".to_string(),
                    count => format!("{count} tasks stopped. Resume them in their threads"),
                };
                EngineLine::new(stand, "The engine is back", detail)
            }
            EngineStand::Down => {
                let failure = cx.client().read(cx).stop.as_ref().and_then(|stop| stop.failure.clone());
                down(failure.unwrap_or_default(), cx)
            }
        };
        Some(line.part(part).round(round).into_any_element())
    }
}

/// The card of an engine that does not start.
fn down(Failure { why, log, .. }: Failure, cx: &App) -> EngineLine {
    let title = "The engine does not start";
    let line = |said: &trace::Said| format!("{} {} {}", words::time(said.at, cx.zone()), said.level, said.text);
    let log: Vec<String> = log.iter().map(line).collect();
    let copied = [title, &why].into_iter().map(str::to_string).chain(log.iter().cloned());
    let copied = copied.filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
    let again = |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        cx.client().update(cx, |client, cx| client.start_again(cx));
    };
    EngineLine::new(EngineStand::Down, title, "Your work is saved. Nothing runs now")
        .why((!why.is_empty()).then_some(why))
        .log(log)
        .child(CopyButton::new("engine-copy", copied, "Copy").label())
        .child(Button::new("engine-again", "Try again").small().on_click(again))
}
