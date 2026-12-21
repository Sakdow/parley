//! The name, the mark and the build of the app, and its next version.

use super::SettingsPage;
use crate::{
    client::Ask as _,
    update::{self, Looked, Update},
};
use ui::prelude::*;

impl SettingsPage {
    pub(super) fn about(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let update = update::entity(cx);
        vec![
            div().flex().py(px(14.)).child(Wordmark::new(44.)).into_any_element(),
            fact("Version", ::link::BUILD, cx).into_any_element(),
            updates(&update, cx),
            div()
                .pt(px(12.))
                .text_color(cx.colors().text_soft)
                .child("Two voices: yours on the left, Claude’s on the right.")
                .into_any_element(),
        ]
    }
}

/// The engine of an installed app puts a new version beside the current one. The next launch opens it.
fn updates(update: &Entity<Update>, cx: &App) -> AnyElement {
    let state = update.read(cx);
    if !state.installed {
        let why = if ::link::dev_build() { "None for a local build" } else { "None, this copy isn’t installed" };
        return fact("Updates", why, cx).into_any_element();
    }
    if let Some(next) = &state.ready {
        return fact("Updates", format!("Version {next} opens next launch"), cx).into_any_element();
    }
    if let Some(skipped) = &state.skipped {
        let entity = update.clone();
        let again =
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| entity.update(cx, |update, cx| update.try_again(cx));
        let button = Button::new("update-again", "Try again").small().busy(state.is_asking()).on_click(again);
        // Nothing waits for the user, so the line has no accent.
        return fact_action("update-skipped", "Updates", format!("{skipped} did not start"), false, button, cx)
            .into_any_element();
    }
    let settings = &cx.replica().settings.update;
    let (id, said, wrong): (&'static str, SharedString, bool) = match &state.looked {
        Some(Looked::Latest) => ("update-latest", "Up to date".into(), false),
        Some(Looked::Failed(why)) => ("update-failed", why.clone(), true),
        None if settings.check_hours == 0 || settings.repo.is_empty() => {
            ("update-off", "Off in settings".into(), false)
        }
        None => ("update-auto", "Automatic".into(), false),
    };
    let entity = update.clone();
    let ask = move |_: &ClickEvent, _: &mut Window, cx: &mut App| entity.update(cx, |update, cx| update.ask(cx));
    let check = Button::new("update-check", "Check now").small().busy(state.is_asking()).on_click(ask);
    fact_action(id, "Updates", said, wrong, check, cx).into_any_element()
}
