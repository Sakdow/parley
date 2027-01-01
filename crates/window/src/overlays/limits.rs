//! The limits of Claude Code, what they do to the work, when they start again, and what fills the week.

use crate::{
    client::{Ask as _, News},
    go::{self, Target},
    limits, words,
};
use protocol::{Command, Credits, Gauge, LimitState, PlanLimit, Query, Reached, Thread, ThreadId, Timestamp};
use std::time::Duration;
use ui::{pixel::Limit, prelude::*};

/// The label of the credits in the list of the other limits.
const EXTRA_USAGE: &str = "extra_usage";
/// The space that the panel keeps with the bottom of the window.
const BELOW: f32 = 12.;
/// A thread that goes on in this time goes on now.
const SOON: Duration = Duration::from_secs(10);

pub struct LimitsView {
    focus: FocusHandle,
    /// The last limit that held the work. It stays until the panel closes, so nothing moves under the pointer.
    scene: Option<Scene>,
    _news: Subscription,
}

#[derive(Clone, Copy)]
struct Scene {
    reached: Reached,
    is_over: bool,
    /// The threads that go on alone at the end of the limit.
    threads: usize,
}

impl EventEmitter<DismissEvent> for LimitsView {}

impl LimitsView {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            // The engine tells the new limits to all the windows.
            cx.ask(Query::LimitsDetail).detach();
            let _news = cx.subscribe(&cx.client(), |_, _, news, cx| {
                if matches!(news, News::Touch(_) | News::Loaded) {
                    cx.notify();
                }
            });
            Self { focus: cx.focus_handle(), scene: None, _news }
        })
    }

    fn follow(&mut self, cx: &App) {
        let waiting = cx.replica().threads.values().filter(|thread| Thread::goes_on(thread).is_some()).count();
        self.scene = match limits::state(cx) {
            LimitState::Waits(reached) | LimitState::Paid(reached) => {
                Some(Scene { reached, is_over: false, threads: waiting })
            }
            LimitState::Back(reached) => {
                let threads = self.scene.map_or(waiting, |scene| scene.threads.max(waiting));
                Some(Scene { reached, is_over: true, threads })
            }
            LimitState::Open => self.scene.map(|scene| Scene { is_over: true, ..scene }),
        };
    }

    fn scene(&self, cx: &App) -> Option<AnyElement> {
        let Scene { reached, is_over, threads } = self.scene?;
        let does = match cx.replica().limits.as_ref() {
            _ if is_over => Limit::Open,
            Some(limits) if reached.paid => Limit::Spends(limits::paid(limits)),
            _ => Limit::Waits(reached.part(cx.now())),
        };
        let (title, text) = says(self.scene?, threads, cx);
        Some(limit_scene(does, title, text, cx).into_any_element())
    }

    /// One of the two limits of the plan. A limit that holds the work says how long it lasts.
    fn plan(name: &'static str, limit: PlanLimit, cx: &App) -> Option<AnyElement> {
        let (gauge, facts) = limits::gauge(limit, LIMIT_WIDE, cx)?;
        let (now, zone) = (cx.now(), cx.zone());
        let percent = format!("{:.0}%", gauge.percent);
        let (end, note) = match (facts.limit, gauge.resets_at) {
            (Limit::Waits(_), Some(at)) => {
                (format!("{} left", words::brief(at.since(now))), format!("Resets {}", words::comes(now, at, zone)))
            }
            (_, Some(at)) => (percent, words::reset(now, at, zone)),
            (_, None) if gauge.percent == 0. => (percent, "Nothing used yet".into()),
            (_, None) => (percent, "No reset time yet".into()),
        };
        Some(limit_gauge(name, facts, end, note, cx).into_any_element())
    }

    fn other(name: String, gauge: Gauge, cx: &App) -> AnyElement {
        let note = match gauge.resets_at {
            Some(at) => words::reset(cx.now(), at, cx.zone()),
            None => "Separate limit".into(),
        };
        limit_line(name, gauge.percent, is_high(gauge.percent, cx), note, cx).into_any_element()
    }

    fn credits(credits: &Credits, cx: &App) -> Option<AnyElement> {
        let used = words::money(credits.used?, credits);
        let percent = credits.percent();
        let note = match credits.max {
            Some(max) => format!("Of {} this month", words::money(max, credits).trim_end_matches(".00")),
            None => "This month".into(),
        };
        let is_high = percent.is_some_and(|percent| is_high(percent, cx));
        Some(credit_line("Credits", used, percent, is_high, note, cx).into_any_element())
    }
}

fn is_high(percent: f32, cx: &App) -> bool {
    protocol::is_high(percent, cx.replica().settings.alerts.limits)
}

/// When the first thread goes on, if this is not now.
fn late(cx: &App) -> Option<Timestamp> {
    let first = cx.replica().threads.values().filter_map(Thread::goes_on).min()?;
    (first > cx.now() + SOON).then_some(first)
}

/// What the limit does to the work, then what comes next.
fn says(scene: Scene, threads: usize, cx: &App) -> (&'static str, String) {
    let Scene { reached, is_over, .. } = scene;
    let starts = |none: &str| match reached.ends_at {
        Some(at) => format!("Your plan starts again {}.", words::comes(cx.now(), at, cx.zone())),
        None => none.to_string(),
    };
    match (is_over, reached.paid) {
        (true, true) => {
            let text = match limits::amount(cx) {
                Some(amount) => format!("Your credits stay at {amount} this month."),
                None => "Your credits do not pay any more.".into(),
            };
            ("Claude is back on your plan", text)
        }
        (true, false) if let Some(at) = late(cx) => ("The limit is reset", format!("{}.", limits::goes_on(at, cx))),
        (true, false) if threads > 0 => {
            let goes = if threads == 1 { "goes" } else { "go" };
            ("The limit is reset", format!("{} {goes} on.", words::count(threads, "thread")))
        }
        (true, false) => ("The limit is reset", "Claude can work again.".into()),
        (false, true) => ("Claude uses your credits", starts("Your plan has nothing left for now.")),
        (false, false) => {
            let title = match reached.limit {
                PlanLimit::FiveHours => "5-hour limit reached",
                PlanLimit::Week => "Weekly limit reached",
            };
            let text = match reached.ends_at.filter(|_| threads > 0) {
                Some(at) => format!("{}.", limits::goes_on(at, cx)),
                None => starts("Claude can do nothing for now."),
            };
            (title, text)
        }
    }
}

/// Closes the overlay, then goes to the new thread that continues this one. A review and a work stay where they are.
pub fn start_fresh<V: EventEmitter<DismissEvent>>(thread: ThreadId, cx: &mut Context<V>) {
    cx.emit(DismissEvent);
    let stays = cx.replica().threads.get(&thread).is_some_and(|thread| !thread.has_own_row());
    let done = cx.command_result(Command::StartFresh { thread: thread.clone() });
    let window = cx.active_window();
    cx.spawn(async move |_, cx| {
        if done.await.is_err() {
            return;
        }
        let Some(window) = window.filter(|_| !stays) else { return };
        let _ = window.update(cx, |_, window, cx| {
            let threads = cx.replica().threads.values().filter(|other| other.id != thread);
            if let Some(new) = threads.max_by_key(|thread| thread.created_at).map(|thread| thread.id.clone()) {
                window.dispatch_action(Box::new(go::Go(Target::Thread(new))), cx);
            }
        });
    })
    .detach();
}

/// The labels of `claude::limits`: a model, or the extra credits.
fn name_of(key: &str) -> String {
    if key == EXTRA_USAGE { "Extra credits".into() } else { format!("Week, {key}") }
}

fn habit(key: &str) -> String {
    match key {
        "long_context" => "Long-context threads".into(),
        "subagent_heavy" => "Subagent-heavy threads".into(),
        "long_sessions" => "Threads active for hours".into(),
        "always_on_context" => "Rules and MCPs on every message".into(),
        "cron" => "Scheduled tasks".into(),
        key => match key.split_once(": ") {
            Some(("agent", name)) => format!("Agent {name}"),
            Some(("skill", name)) => format!("Skill {name}"),
            Some(("plugin", name)) => format!("Plugin {name}"),
            Some(("mcp_server", name)) => format!("MCP {name}"),
            _ => key.replace('_', " "),
        },
    }
}

impl Focusable for LimitsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LimitsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow(cx);
        let known = cx.replica().limits.clone().unwrap_or_default();
        let plan = [("5 hours", PlanLimit::FiveHours), ("Week", PlanLimit::Week)];
        let plan = plan.into_iter().filter_map(|(name, limit)| Self::plan(name, limit, cx));
        let credits = known.credits.as_ref().filter(|credits| credits.on);
        let credits = credits.and_then(|credits| Self::credits(credits, cx));
        // The amount says more than the percentage of the same credits.
        let has_amount = credits.is_some();
        let others = known.others.iter().filter(|(key, _)| !has_amount || key != EXTRA_USAGE);
        let others = others.map(|(key, gauge)| Self::other(name_of(key), *gauge, cx));
        let gauges: Vec<_> = plan.chain(others).chain(credits).collect();
        let heavy = known.heavy.iter();
        let heavy: Vec<_> =
            heavy.map(|share| drop_line(habit(&share.label), format!("{:.0}%", share.percent), cx)).collect();
        let card =
            drop_card("limits-view", &self.focus, cx).role(accesskit::Role::Dialog).aria_label("Claude Code limits");
        let title = (!heavy.is_empty()).then(|| section_title("What fills your week", no_line(), cx).pt(px(2.)));
        let high = window.viewport_size().height - px(size::TOP_BAR + BELOW);
        // The command palette opens the panel before the first reading too.
        let none = gauges.is_empty().then(|| drop_line("Not known yet", "", cx));
        let content = limits_body().children(self.scene(cx)).children(gauges).children(none);
        let content = content.children(title).children(heavy);
        card.max_h(high).overflow_y_scroll().child(content)
    }
}
