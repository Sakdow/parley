//! The version of the app, the next one, and what the app needs on this computer.

use super::{
    SettingsPage,
    row::{Group, Line, group, switch},
};
use crate::{
    client::Ask as _,
    go::{self, Target},
    setup,
    update::{self, Looked, Update},
    words,
};
use protocol::Command;
use ui::prelude::*;

impl SettingsPage {
    pub(super) fn about(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let update = update::entity(cx);
        let version = Line::new("Version", "").control(setting_value(::link::BUILD, cx));
        let experimental = update.read(cx).installed.then(|| self.experimental(cx));
        let rows = [version, updates(&update, cx)].into_iter().chain(experimental).chain([setup_line(cx)]);
        vec![group("", rows)]
    }

    fn experimental(&self, cx: &Context<Self>) -> Line {
        let this = cx.weak_entity();
        let set = move |on, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.take_experimental(on, cx));
        };
        let on = self.settings(cx).update.experimental;
        switch("experimental", "Experimental versions", "You get them before the others", on, set)
    }

    /// The engine looks for a version once it has the new setting.
    fn take_experimental(&mut self, on: bool, cx: &mut Context<Self>) {
        let mut settings = self.settings(cx);
        settings.update.experimental = on;
        let saved = cx.command_result(Command::UpdateSettings(settings.clone().into()));
        self.wanted = Some(settings);
        let update = update::entity(cx);
        cx.spawn(async move |_, cx| {
            if saved.await.is_ok() {
                update.update(cx, |update, cx| update.ask(cx));
            }
        })
        .detach();
        cx.notify();
    }
}

/// The way back to the page Setup. The sidebar shows it only when something is missing.
fn setup_line(cx: &App) -> Line {
    let detail = match setup::not_ready(cx.replica()) {
        0 => "All the parts are ready".to_string(),
        count => format!("{} to set up", words::count(count, "part")),
    };
    Line::new("Setup", detail).control(Button::new("open-setup", "Open").on_click(go::go(Target::Setup)))
}

fn how_often(hours: u32) -> String {
    match hours {
        1 => "The app looks every hour".into(),
        _ => format!("The app looks every {}", words::count(hours as usize, "hour")),
    }
}

/// The engine of an installed app puts a new version beside the current one. The next launch opens it.
fn updates(update: &Entity<Update>, cx: &App) -> Line {
    let state = update.read(cx);
    let line = |said: SharedString| Line::new("Updates", said);
    if !state.installed {
        return line(if ::link::dev_build() { "None for a local build" } else { "This copy is not installed" }.into());
    }
    if let Some(next) = &state.ready {
        return line(format!("Version {next} opens at the next start").into());
    }
    if let Some(skipped) = &state.skipped {
        let entity = update.clone();
        let again =
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| entity.update(cx, |update, cx| update.try_again(cx));
        let button = Button::new("update-again", "Try again").busy(state.is_asking()).on_click(again);
        return line(format!("{skipped} did not start").into()).id("update-skipped").control(button);
    }
    let settings = &cx.replica().settings.update;
    let line = match &state.looked {
        Some(Looked::Latest) => line("You have the last version".into()).id("update-latest"),
        Some(Looked::Failed(why)) => line("".into()).id("update-failed").wrong(Some(why.clone())),
        None if settings.check_hours == 0 || settings.repo.is_empty() => {
            line("Off in the file of the settings".into()).id("update-off")
        }
        None => line(how_often(settings.check_hours).into()).id("update-auto"),
    };
    let entity = update.clone();
    let ask = move |_: &ClickEvent, _: &mut Window, cx: &mut App| entity.update(cx, |update, cx| update.ask(cx));
    line.control(Button::new("update-check", "Check now").busy(state.is_asking()).on_click(ask))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_updates_say_how_often_the_app_looks() {
        assert_eq!(how_often(1), "The app looks every hour");
        assert_eq!(how_often(6), "The app looks every 6 hours");
    }
}
