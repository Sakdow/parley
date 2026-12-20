//! When the app calls the user, how it looks, and the session that repairs it.

use super::{
    SettingsPage,
    row::{Line, choice, nearest, switch},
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

    pub(super) fn notify(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Notify { pull_arrived, messages_ready, remarks, decisions, turns } = self.settings(cx).notify;
        [
            switch(
                "pull-arrived",
                "A PR needs your review",
                "Offers to start the review or open the PR.",
                pull_arrived,
                self.set(|s, on| s.notify.pull_arrived = on, cx),
            ),
            switch(
                "messages-ready",
                "Review drafts are ready",
                "Claude finished reviewing. Nothing sent yet.",
                messages_ready,
                self.set(|s, on| s.notify.messages_ready = on, cx),
            ),
            switch(
                "remarks",
                "Your PR gets a comment",
                "Opens a thread to handle it.",
                remarks,
                self.set(|s, on| s.notify.remarks = on, cx),
            ),
            switch(
                "decisions",
                "Claude asks a question",
                "Only when no app window is in front.",
                decisions,
                self.set(|s, on| s.notify.decisions = on, cx),
            ),
            switch(
                "turns",
                "A thread finishes your request",
                "Lists the files to review. Click to open the thread.",
                turns,
                self.set(|s, on| s.notify.turns = on, cx),
            ),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    pub(super) fn look(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = self.settings(cx);
        let contrast = closest(&CONTRASTS, hundredths(settings.contrast));
        let text = closest(&SIZES, hundredths(settings.text_size));
        [
            Line::new("Theme", "System follows your desktop.").control(choice(
                "theme",
                &THEMES,
                settings.theme,
                self.set(|s, theme| s.theme = theme, cx),
            )),
            Line::new("Contrast", "Spreads the grays apart.").control(choice(
                "contrast",
                &CONTRASTS,
                contrast,
                self.set(|s, value: u32| s.contrast = value as f32 / 100., cx),
            )),
            Line::new("Text size", "Row heights stay the same.").control(choice(
                "text-size",
                &SIZES,
                text,
                self.set(|s, value: u32| s.text_size = value as f32 / 100., cx),
            )),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    pub(super) fn faults(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(Maintainer { on, source, per_hour, .. }) = self.settings(cx).maintainer else {
            return vec![
                Line::new(
                    "No linked session",
                    "Pick the app’s source folder. Claude studies each error there and proposes a fix.",
                )
                .control(Button::new("link", "Link session").on_click(|_, _, cx| link::pick_source(cx)))
                .into_any_element(),
            ];
        };
        let off = |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::UnlinkMaintainer);
        let folder = words::path(&source);
        let maintainer = |settings: &mut Settings, change: &dyn Fn(&mut Maintainer)| {
            if let Some(maintainer) = &mut settings.maintainer {
                change(maintainer);
            }
        };
        [
            switch(
                "maintain",
                "Study app errors",
                "Claude reads the code and proposes. Nothing changes without your approval.",
                on,
                self.set(move |s, on| maintainer(s, &|m| m.on = on), cx),
            ),
            Line::new("Studies per hour", "At most. Each counts toward your limits.").control(choice(
                "per-hour",
                &PER_HOUR,
                closest(&PER_HOUR, per_hour),
                self.set(move |s, count| maintainer(s, &|m| m.per_hour = count), cx),
            )),
            Line::new("Source folder", folder)
                .control(Button::new("source", "Change folder").on_click(|_, _, cx| link::pick_source(cx))),
            Line::new("Linked session", "Unlinking keeps the errors. Claude stops studying them.").control(
                div()
                    .row()
                    .gap(px(4.))
                    .child(Button::new("unlink", "Unlink").quiet().on_click(off))
                    .child(Button::new("see-faults", self.fault_count(cx)).on_click(go::go(go::Target::Faults(None)))),
            ),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    fn fault_count(&self, cx: &App) -> String {
        let faults = cx.replica().faults.values().filter(|fault| fault.state.is_open());
        match faults.count() {
            0 => "View page".into(),
            count => format!("View {}", words::count(count, "error")),
        }
    }
}
