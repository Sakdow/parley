//! When the app calls the user. The sample shows the notification of the switch under the pointer or the keyboard.

use super::{
    SettingsPage,
    row::{Group, Line, Row, group, line_id, number},
};
use protocol::Notify;
use ui::prelude::*;

const LIMITS: [(u32, &str); 3] = [(60, "60 %"), (75, "75 %"), (90, "90 %")];

/// How a notification looks.
struct Told {
    kind: &'static str,
    title: &'static str,
    detail: &'static str,
    /// The first button of its card. Without it only the system shows it.
    action: Option<&'static str>,
}

struct Call {
    id: &'static str,
    name: &'static str,
    detail: &'static str,
    group: &'static str,
    slot: fn(&mut Notify) -> &mut bool,
    told: Told,
}

const PULLS: &str = "Pull requests";
const WORK: &str = "Your work";
/// The system shows these ones, when no window of the app is in front.
const BY_SYSTEM: &str = "By the system, when the app is not in front";

const CALLS: [Call; 6] = [
    Call {
        id: "pull-arrived",
        name: "A PR needs your review",
        detail: "One click starts the review",
        group: PULLS,
        slot: |notify| &mut notify.pull_arrived,
        told: Told {
            kind: "New PR to review",
            title: "Split the long answers",
            detail: "Camille, nodes",
            action: Some("Start review"),
        },
    },
    Call {
        id: "messages-ready",
        name: "A review is ready",
        detail: "Claude read the PR and its comments wait for you",
        group: PULLS,
        slot: |notify| &mut notify.messages_ready,
        told: Told {
            kind: "Review ready",
            title: "Split the long answers",
            detail: "3 comments, nodes",
            action: Some("Read"),
        },
    },
    Call {
        id: "remarks",
        name: "Your PR gets a comment",
        detail: BY_SYSTEM,
        group: PULLS,
        slot: |notify| &mut notify.remarks,
        told: Told {
            kind: "",
            title: "2 comments on your PR",
            detail: "#128 Keep the order of the parts",
            action: None,
        },
    },
    Call {
        id: "decisions",
        name: "Claude asks a question",
        detail: "When you are not in its conversation",
        group: WORK,
        slot: |notify| &mut notify.decisions,
        told: Told {
            kind: "Question",
            title: "Which limit does the channel have?",
            detail: "Truncated answers",
            action: Some("Answer"),
        },
    },
    Call {
        id: "turns",
        name: "A work ends",
        detail: BY_SYSTEM,
        group: WORK,
        slot: |notify| &mut notify.turns,
        told: Told { kind: "", title: "“Truncated answers” is done", detail: "3 files to review", action: None },
    },
    Call {
        id: "todos",
        name: "A todo is for today",
        detail: "Once a day, after 9:00",
        group: WORK,
        slot: |notify| &mut notify.todos,
        told: Told { kind: "", title: "2 todos for today", detail: "Read the plan, Answer Camille", action: None },
    },
];

/// The notification that the sample shows, and the switches as stops of the Tab key.
pub struct Calls {
    shown: usize,
    stops: Vec<FocusHandle>,
}

impl Calls {
    pub fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> (Self, Vec<Subscription>) {
        let stops: Vec<_> = CALLS.iter().map(|_| cx.focus_handle().tab_index(0).tab_stop(true)).collect();
        let watch = stops
            .iter()
            .enumerate()
            .map(|(at, stop)| cx.on_focus(stop, window, move |this: &mut SettingsPage, _, cx| this.show_call(at, cx)));
        let watch = watch.collect();
        (Self { shown: 0, stops }, watch)
    }
}

impl SettingsPage {
    fn show_call(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.calls.shown != at {
            self.calls.shown = at;
            cx.notify();
        }
    }

    pub(super) fn notify(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let settings = self.settings(cx);
        let mut notify = settings.notify;
        let lines = |name: &'static str, notify: &mut Notify| {
            let calls = CALLS.iter().enumerate().filter(|(_, call)| call.group == name);
            group(name, calls.map(|(at, call)| self.call(at, call, *(call.slot)(notify), cx)).collect::<Vec<_>>())
        };
        let limits = number(
            "limits-from",
            ("Orange from", "On the 5 hours and on the week"),
            &LIMITS,
            settings.alerts.limits,
            |value| format!("{value} %"),
            self.set(|s, value| s.alerts.limits = value, cx),
        );
        vec![
            group("", [Row::sample(self.told(cx))]),
            lines(PULLS, &mut notify),
            lines(WORK, &mut notify),
            group("Limits", [limits]),
        ]
    }

    fn call(&self, at: usize, call: &Call, on: bool, cx: &Context<Self>) -> Line {
        let slot = call.slot;
        let (set, this) = (self.set(move |s, on| *slot(&mut s.notify) = on, cx), cx.weak_entity());
        let toggle = set.clone();
        let mut switch = Switch::new(call.id, call.name, on).on_toggle(set);
        if let Some(stop) = self.calls.stops.get(at) {
            switch = switch.focus(stop);
        }
        Line::new(call.name, call.detail)
            .control(switch)
            .click(line_id(call.id), move |_, window, cx| toggle(!on, window, cx))
            .on_hover(move |over, _, cx| {
                if *over {
                    let _ = this.update(cx, |this, cx| this.show_call(at, cx));
                }
            })
    }

    fn told(&self, cx: &App) -> Div {
        let call = CALLS.get(self.calls.shown).unwrap_or(&CALLS[0]);
        let Told { kind, title, detail, action } = &call.told;
        let kind: SharedString = if kind.is_empty() { Edition::of(cx).product().into() } else { (*kind).into() };
        let notice = Notice::new(("notify-sample-card", self.calls.shown), kind.clone(), *title).detail(*detail);
        let notice = match action {
            Some(action) => notice
                .asks()
                .child(Button::new("sample-act", *action).small().no_tab_stop())
                .child(Button::new("sample-later", "Later").small().quiet().no_tab_stop()),
            None => notice.mark(Mark::new(12.)),
        };
        sample("notify-sample", format!("{kind}: {title}"), [sample_notice(notice)], cx)
    }
}
