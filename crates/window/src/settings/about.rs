//! The name, the mark and the build of the app, and its next version.

use super::SettingsPage;
use crate::client::Ask as _;
use ui::prelude::*;

impl SettingsPage {
    pub(super) fn about(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            div().flex().py(px(14.)).child(Wordmark::new(44.)).into_any_element(),
            fact("Version", ::link::BUILD, cx).into_any_element(),
            fact("Updates", updates(cx), cx).into_any_element(),
            div()
                .pt(px(12.))
                .text_color(cx.colors().text_soft)
                .child("Two voices: yours on the left, Claude’s on the right.")
                .into_any_element(),
        ]
    }
}

/// The engine of an installed app puts a new version beside the current one. The next launch opens it.
fn updates(cx: &App) -> String {
    if ::link::dev_build() {
        return "None for a local build".into();
    }
    let Some(install) = ::link::Install::here() else { return "None, this copy isn’t installed".into() };
    let settings = &cx.replica().settings.update;
    match install.current() {
        Some(next) if next != ::link::BUILD => format!("Version {next} opens next launch"),
        _ if settings.check_hours == 0 || settings.repo.is_empty() => "Off in settings".into(),
        _ => "Automatic".into(),
    }
}
