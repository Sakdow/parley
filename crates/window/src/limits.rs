//! What a limit of the plan does to the work of Claude: the gauges of the header, and what the lists say of a work that
//! waits for the end of the limit.

use crate::{
    client::Ask as _,
    go::{self, Overlay},
    words,
};
use protocol::{Gauge, LimitState, Limits, PlanLimit, Pull, Reached, Thread, ThreadId, TicketId, Timestamp};
use std::time::Duration;
use ui::{
    pixel::{GaugeFacts, Limit, owl::Mood},
    prelude::*,
};

/// The width of the two gauges of the header, in points.
const FIVE_HOURS: usize = 48;
const WEEK: usize = 26;
const MINUTE: i64 = 60_000;
/// The time of the day and the clock of the timers do not agree to the millisecond.
const LATE: Duration = Duration::from_millis(20);

pub fn state(cx: &App) -> LimitState {
    cx.replica().limits.as_ref().map_or(LimitState::Open, |limits| limits.plan(cx.now()))
}

/// The owl of the app sleeps while Claude can do nothing.
pub fn mood(cx: &App) -> Mood {
    if matches!(state(cx), LimitState::Waits(_)) { Mood::Sleeps } else { Mood::Awake }
}

/// A limit, and its drawing of this width.
pub fn gauge(limit: PlanLimit, width: usize, cx: &App) -> Option<(Gauge, GaugeFacts)> {
    let limits = cx.replica().limits.as_ref()?;
    let gauge = limits.gauge(limit, cx.now())?;
    let does = match state(cx) {
        LimitState::Waits(reached) if reached.limit == limit => Limit::Waits(reached.part(cx.now())),
        LimitState::Paid(reached) if reached.limit == limit => Limit::Spends(paid(limits)),
        _ => Limit::Open,
    };
    let is_high = protocol::is_high(gauge.percent, cx.replica().settings.alerts.limits);
    Some((gauge, GaugeFacts { width, used: gauge.percent / 100., is_high, limit: does }))
}

/// What the credits paid this month.
pub fn paid(limits: &Limits) -> u64 {
    limits.credits.as_ref().and_then(|credits| credits.used).unwrap_or_default()
}

/// The same with its currency. `None` if Claude Code did not say the amount.
pub fn amount(cx: &App) -> Option<String> {
    let credits = cx.replica().limits.as_ref()?.credits.as_ref()?;
    Some(words::money(credits.used?, credits))
}

/// What a work says while it waits for the end of the limit: `Back at 20:00`.
pub fn back(thread: &Thread, cx: &App) -> Option<String> {
    Some(format!("Back {}", words::comes_short(cx.now(), thread.goes_on()?, cx.zone())))
}

pub fn back_of(thread: Option<&ThreadId>, cx: &App) -> Option<String> {
    back(cx.replica().threads.get(thread?)?, cx)
}

pub fn back_of_pull(pull: &Pull, cx: &App) -> Option<String> {
    back_of(pull.review.thread.as_ref(), cx)
}

pub fn back_of_ticket(ticket: &TicketId, cx: &App) -> Option<String> {
    back_of(cx.replica().work_on(ticket).map(|work| &work.thread), cx)
}

/// `Claude goes on at 20:00`, `Claude goes on Thursday at 08:00`.
pub fn goes_on(at: Timestamp, cx: &App) -> String {
    let comes = words::comes(cx.now(), at, cx.zone());
    format!("Claude goes on {}", comes.trim_start_matches("on "))
}

/// Draws the windows again when the limit changes without news of the engine.
#[derive(Default)]
struct Clock {
    at: Option<Timestamp>,
    timer: Option<Task<()>>,
}

fn next_change(cx: &App) -> Option<Timestamp> {
    let now = cx.now();
    let ends = cx.replica().limits.as_ref()?.next_change(now);
    let minute = Timestamp((now.0 / MINUTE + 1) * MINUTE);
    let minute = matches!(state(cx), LimitState::Waits(_)).then_some(minute);
    [ends, minute].into_iter().flatten().min()
}

fn keep_time(window: &mut Window, cx: &mut App) {
    let next = next_change(cx);
    let clock = window.use_keyed_state("limits-clock", cx, |_, _| Clock::default());
    clock.update(cx, |clock, cx| {
        if clock.at == next {
            return;
        }
        clock.at = next;
        let now = cx.now();
        clock.timer = next.map(|at| {
            let timer = cx.background_executor().timer(at.since(now) + LATE);
            cx.spawn(async move |clock, cx| {
                timer.await;
                let _ = clock.update(cx, |clock: &mut Clock, cx| {
                    clock.at = None;
                    cx.refresh_windows();
                });
            })
        });
    });
}

/// The two limits that stop the work of the user. A limit that is not known shows nothing.
pub fn header(window: &mut Window, cx: &mut App) -> Option<impl IntoElement + use<>> {
    keep_time(window, cx);
    let marks = [mark("5h", PlanLimit::FiveHours, FIVE_HOURS, cx), mark("Week", PlanLimit::Week, WEEK, cx)];
    let (spoken, marks): (Vec<_>, Vec<_>) = marks.into_iter().flatten().unzip();
    let spoken = format!("Claude Code limits, {}", spoken.join(", "));
    (!marks.is_empty()).then(|| limit_marks(spoken, marks, cx).on_click(go::open(Overlay::Limits)))
}

/// What a screen reader says of a limit, and what the header shows.
fn mark(name: &'static str, limit: PlanLimit, width: usize, cx: &App) -> Option<(String, LimitMark)> {
    let (gauge, facts) = gauge(limit, width, cx)?;
    let is_it = |reached: &Reached| reached.limit == limit;
    let (text, coin, news) = match state(cx) {
        LimitState::Waits(reached) if is_it(&reached) => (waits(reached, cx), None, false),
        LimitState::Paid(reached) if is_it(&reached) => {
            let coin = cx.replica().limits.as_ref().map(paid);
            (amount(cx).unwrap_or_else(|| "Credits".into()), coin, false)
        }
        LimitState::Back(reached) if is_it(&reached) => {
            (if reached.paid { "Back on your plan" } else { "Limit reset" }.into(), None, true)
        }
        _ => (format!("{:.0}%", gauge.percent), None, false),
    };
    let spoken = if coin.is_some() { format!("{name}, paid with credits, {text}") } else { format!("{name} {text}") };
    Some((spoken, LimitMark::new(name, facts, text).coin(coin).news(news)))
}

fn waits(reached: Reached, cx: &App) -> String {
    match reached.ends_at {
        Some(at) => format!("Back {}", words::comes_short(cx.now(), at, cx.zone())),
        None => "Limit reached".into(),
    }
}
