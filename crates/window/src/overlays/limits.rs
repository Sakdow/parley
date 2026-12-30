//! The limits of Claude Code, when they start again, and what fills the week.

use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use protocol::{Command, Gauge, Limits, Query, Reply, ThreadId};
use ui::prelude::*;

pub struct LimitsView {
    limits: Limits,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for LimitsView {}

impl LimitsView {
    pub fn new(cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let detail = cx.ask(Query::LimitsDetail);
            cx.spawn(async move |this, cx| {
                let Ok(Reply::Limits(limits)) = detail.await else { return };
                let _ = this.update(cx, |this, cx| {
                    this.limits = limits;
                    cx.notify();
                });
            })
            .detach();
            let limits = cx.replica().limits.clone().unwrap_or_default();
            Self { limits, focus: cx.focus_handle() }
        })
    }

    fn gauge(name: String, gauge: Gauge, cx: &App) -> AnyElement {
        let full = gauge.percent >= cx.replica().settings.alerts.limits as f32;
        let note = match gauge.resets_at {
            Some(at) => words::reset(cx.now(), at, cx.zone()),
            None => "Separate limit".into(),
        };
        limit_line(name, gauge.percent, full, note, cx).into_any_element()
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
    if key == "extra_usage" { "Extra credits".into() } else { format!("Week, {key}") }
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let limits = &self.limits;
        let main = [("5 hours", limits.five_hours), ("Week", limits.week)];
        let main = main.into_iter().filter_map(|(name, gauge)| Some((name.to_string(), gauge?)));
        let others = limits.others.iter().map(|(key, gauge)| (name_of(key), *gauge));
        let gauges: Vec<_> = main.chain(others).map(|(name, gauge)| Self::gauge(name, gauge, cx)).collect();
        let heavy = limits.heavy.iter();
        let heavy: Vec<_> =
            heavy.map(|share| drop_line(habit(&share.label), format!("{:.0}%", share.percent), cx)).collect();
        let card =
            drop_card("limits-view", &self.focus, cx).role(accesskit::Role::Dialog).aria_label("Claude Code limits");
        let title = (!heavy.is_empty()).then(|| section_title("What fills your week", no_line(), cx).pt(px(2.)));
        card.children(gauges).children(title).children(heavy)
    }
}
