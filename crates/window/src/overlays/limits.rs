//! The limits of Claude Code, when they start again, and what fills the week.

use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use protocol::{Command, Gauge, Limits, Query, Reply, ThreadId};
use ui::prelude::*;

pub struct LimitsView {
    thread: Option<ThreadId>,
    limits: Limits,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for LimitsView {}

impl LimitsView {
    pub fn new(thread: Option<ThreadId>, cx: &mut App) -> Entity<Self> {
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
            Self { thread, limits, focus: cx.focus_handle() }
        })
    }

    fn gauge(name: String, gauge: Gauge, cx: &App) -> Div {
        let c = cx.colors();
        let full = gauge.percent >= cx.replica().settings.alerts.limits as f32;
        let note = match gauge.resets_at {
            Some(at) => words::reset(cx.now(), at, cx.zone()),
            None => "Separate limit".into(),
        };
        div()
            .col()
            .gap(px(2.))
            .px(px(16.))
            .py(px(7.))
            .child(
                div()
                    .row()
                    .gap(px(12.))
                    .child(div().w(px(112.)).flex_none().truncate().child(name))
                    .child(div().fill().child(Meter::new(gauge.percent).thick().tone(if full {
                        Tone::Signal
                    } else {
                        Tone::Text
                    })))
                    .child(
                        div()
                            .w(px(44.))
                            .flex_none()
                            .text_right()
                            .when(full, |el| el.text_color(c.signal_text))
                            .child(format!("{:.0}%", gauge.percent)),
                    ),
            )
            .child(div().pl(px(124.)).type_small().text_color(c.text_faint).child(note))
    }

    fn start_fresh(&mut self, cx: &mut Context<Self>) {
        if let Some(thread) = self.thread.clone() {
            start_fresh(thread, cx);
        }
    }
}

/// Closes the overlay, then goes to the new thread that continues this one.
pub fn start_fresh<V: EventEmitter<DismissEvent>>(thread: ThreadId, cx: &mut Context<V>) {
    cx.emit(DismissEvent);
    let done = cx.command_result(Command::StartFresh { thread: thread.clone() });
    let window = cx.active_window();
    cx.spawn(async move |_, cx| {
        if done.await.is_err() {
            return;
        }
        let Some(window) = window else { return };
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
        let c = *cx.colors();
        let limits = &self.limits;
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent));
        let fresh = cx.listener(|this, _: &ClickEvent, _, cx| this.start_fresh(cx));
        let main = [("5 hours", limits.five_hours), ("Week", limits.week)];
        let main = main.into_iter().filter_map(|(name, gauge)| Some((name.to_string(), gauge?)));
        let others = limits.others.iter().map(|(key, gauge)| (name_of(key), *gauge));
        let gauges: Vec<_> = main.chain(others).map(|(name, gauge)| Self::gauge(name, gauge, cx)).collect();
        div()
            .id("limits-view")
            .track_focus(&self.focus)
            .floating(cx)
            .col()
            .w(px(404.))
            .child(
                div()
                    .row()
                    .justify_between()
                    .pl(px(16.))
                    .pr(px(8.))
                    .pt(px(10.))
                    .pb(px(4.))
                    .child(div().type_title().child("Claude Code limits"))
                    .child(Button::icon("close", Icon::Close, "Close").key("Esc").on_click(close)),
            )
            .children(gauges)
            .when(!limits.heavy.is_empty(), |el| {
                el.child(
                    div()
                        .col()
                        .mt(px(8.))
                        .px(px(16.))
                        .pt(px(10.))
                        .pb(px(6.))
                        .border_t_1()
                        .border_color(c.line)
                        .child(section_title("What fills your week", div(), cx).pb(px(4.)))
                        .children(limits.heavy.iter().map(|share| {
                            div().row().justify_between().min_h(px(size::TREE_ROW)).child(habit(&share.label)).child(
                                div().type_small().text_color(c.text_faint).child(format!("{:.0}%", share.percent)),
                            )
                        }))
                        .child(
                            div()
                                .type_small()
                                .text_color(c.text_faint)
                                .pt(px(2.))
                                .child("A thread can count in several rows."),
                        ),
                )
            })
            .when(self.thread.is_some(), |el| {
                el.child(
                    div()
                        .row()
                        .gap(px(12.))
                        .mt(px(4.))
                        .pl(px(16.))
                        .pr(px(12.))
                        .pt(px(10.))
                        .pb(px(12.))
                        .border_t_1()
                        .border_color(c.line)
                        .child(div().fill().child("A new thread starts from this summary, without the history."))
                        .child(Button::new("fresh", "Start fresh").on_click(fresh)),
                )
            })
            .when(self.thread.is_none(), |el| el.pb(px(8.)))
    }
}
