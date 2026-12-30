//! When the app calls the user, how it looks, and the session that repairs it.

use super::{
    SettingsPage,
    row::{Group, Line, choice, group, nearest, switch},
};
use crate::{client::Ask as _, faults::link, go, words};
use protocol::{Command, Maintainer, Notify, Settings, ThemeChoice};
use ui::prelude::*;

const THEMES: [(ThemeChoice, &str); 3] =
    [(ThemeChoice::Dark, "Dark"), (ThemeChoice::Light, "Light"), (ThemeChoice::System, "System")];
const CONTRASTS: [(u32, &str); 4] = [(85, "Soft"), (100, "Normal"), (115, "High"), (130, "Max")];
const SIZES: [(u32, &str); 4] = [(92, "Small"), (100, "Normal"), (108, "Large"), (116, "Extra large")];
const PER_HOUR: [(u32, &str); 3] = [(2, "2"), (6, "6"), (12, "12")];

fn hundredths(value: f32) -> u32 {
    (value * 100.).round() as u32
}

fn closest(values: &[(u32, &str)], now: u32) -> u32 {
    let values: Vec<u32> = values.iter().map(|(value, _)| *value).collect();
    nearest(&values, now)
}

impl SettingsPage {
    /// A listener that changes one field.
    pub(super) fn set<T: 'static>(
        &self,
        put: impl Fn(&mut Settings, T) + Clone + 'static,
        cx: &Context<Self>,
    ) -> impl Fn(T, &mut Window, &mut App) + Clone + 'static {
        let this = cx.weak_entity();
        move |value, _, cx| {
            let put = put.clone();
            let _ = this.update(cx, |this, cx| this.change(|settings| put(settings, value), cx));
        }
    }

    pub(super) fn notify(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let Notify { pull_arrived, messages_ready, remarks, decisions, turns } = self.settings(cx).notify;
        let rows = [
            switch(
                "pull-arrived",
                "A PR needs your review",
                "By the system too if the window is closed",
                pull_arrived,
                self.set(|s, on| s.notify.pull_arrived = on, cx),
            ),
            switch(
                "messages-ready",
                "A review is ready",
                "Claude read the PR and its comments wait for you",
                messages_ready,
                self.set(|s, on| s.notify.messages_ready = on, cx),
            ),
            switch(
                "remarks",
                "Your PR gets a comment",
                "A click opens a conversation to answer it",
                remarks,
                self.set(|s, on| s.notify.remarks = on, cx),
            ),
            switch(
                "decisions",
                "Claude asks a question",
                "If no window of the app is in front",
                decisions,
                self.set(|s, on| s.notify.decisions = on, cx),
            ),
            switch(
                "turns",
                "A work ends",
                "Claude did what you asked, and the files wait for you",
                turns,
                self.set(|s, on| s.notify.turns = on, cx),
            ),
        ];
        vec![group("Tell me when", rows)]
    }

    pub(super) fn look(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let settings = self.settings(cx);
        let contrast = closest(&CONTRASTS, hundredths(settings.contrast));
        let text = closest(&SIZES, hundredths(settings.text_size));
        let rows = [
            Line::new("Theme", "").control(choice(
                "theme",
                &THEMES,
                settings.theme,
                self.set(|s, theme| s.theme = theme, cx),
            )),
            Line::new("Contrast", "").control(choice(
                "contrast",
                &CONTRASTS,
                contrast,
                self.set(|s, value: u32| s.contrast = value as f32 / 100., cx),
            )),
            Line::new("Text size", "").control(choice(
                "text-size",
                &SIZES,
                text,
                self.set(|s, value: u32| s.text_size = value as f32 / 100., cx),
            )),
        ];
        vec![group("", rows)]
    }

    pub(super) fn faults(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let see = Button::new("see-faults", self.fault_count(cx)).quiet().on_click(go::go(go::Target::Faults(None)));
        let Some(Maintainer { on, source, per_hour, thread, .. }) = self.settings(cx).maintainer else {
            let pick = Button::new("link", "Link session").on_click(|_, _, cx| link::pick_source(cx));
            let none = Line::new("Linked session", "Pick the sources of the app. Claude studies each error there.");
            return vec![group("", [none.control(setting_buttons([see, pick]))])];
        };
        let off = |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::UnlinkMaintainer);
        let title = thread.and_then(|id| cx.replica().threads.get(&id).map(words::thread_title));
        let maintainer = |settings: &mut Settings, change: &dyn Fn(&mut Maintainer)| {
            if let Some(maintainer) = &mut settings.maintainer {
                change(maintainer);
            }
        };
        let rows = [
            Line::new("Linked session", title.unwrap_or_else(|| "It starts with the next error".into()))
                .control(setting_buttons([see, Button::new("unlink", "Unlink").on_click(off)])),
            switch(
                "maintain",
                "Study the errors alone",
                "Claude looks for the cause and proposes a fix",
                on,
                self.set(move |s, on| maintainer(s, &|m| m.on = on), cx),
            ),
            Line::new("Studies per hour", "Each one counts in your limits").control(choice(
                "per-hour",
                &PER_HOUR,
                closest(&PER_HOUR, per_hour),
                self.set(move |s, count| maintainer(s, &|m| m.per_hour = count), cx),
            )),
            Line::new("Sources of the app", words::path(&source))
                .control(Button::new("source", "Change").on_click(|_, _, cx| link::pick_source(cx))),
        ];
        vec![group("", rows)]
    }

    fn fault_count(&self, cx: &App) -> String {
        let faults = cx.replica().faults.values().filter(|fault| fault.state.is_open());
        match faults.count() {
            0 => "See the page".into(),
            count => format!("See {}", words::count(count, "error")),
        }
    }
}
