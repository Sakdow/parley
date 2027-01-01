//! The next version of the app: how it comes, where it is, and why it did not come.

use super::{
    SettingsPage,
    row::{Group, Line, group, switch},
};
use crate::{
    client::Ask as _,
    top_bar::step_name,
    update::{self, Restart, Shown, Update},
    words,
};
use protocol::{Command, Settings};
use ui::prelude::*;

impl SettingsPage {
    pub(super) fn updates(&self, cx: &mut Context<Self>) -> Group {
        let update = update::entity(cx);
        if !update.read(cx).installed {
            let why = if ::link::dev_build() { "None for a local build" } else { "This copy is not installed" };
            return group("Updates", [Line::new("Look for updates", why)]);
        }
        let settings = self.settings(cx).update;
        let set = |change: fn(&mut Settings, bool)| {
            let this = cx.weak_entity();
            move |on, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.choose_updates(change, on, cx));
            }
        };
        let automatic = set(|settings, on| settings.update.automatic = on);
        let experimental = set(|settings, on| settings.update.experimental = on);
        let rows = [
            switch("automatic", "Automatic updates", "Installs updates by itself", settings.automatic, automatic),
            next_version(&update, cx),
            switch(
                "experimental",
                "Experimental versions",
                "You get them before the others",
                settings.experimental,
                experimental,
            ),
        ];
        group("Updates", rows)
    }

    /// The engine looks for a version once it has the new setting.
    fn choose_updates(&mut self, change: fn(&mut Settings, bool), on: bool, cx: &mut Context<Self>) {
        let mut settings = self.settings(cx);
        change(&mut settings, on);
        let saved = cx.command_result(Command::UpdateSettings(settings.into()));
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

fn next_version(update: &Entity<Update>, cx: &App) -> Line {
    let state = update.read(cx);
    let button = |id: &'static str, name: &'static str, act: fn(&mut Update, &mut Context<Update>)| {
        let entity = update.clone();
        let click = move |_: &ClickEvent, _: &mut Window, cx: &mut App| entity.update(cx, act);
        Button::new(id, name).busy(state.is_asking()).on_click(click)
    };
    let restart = |now| {
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| window.dispatch_action(Box::new(Restart { now }), cx)
    };
    let known = &cx.replica().update;
    match state.shown() {
        Some(Shown::Running(version, step)) => {
            return Line::new(format!("Version {version}"), "It installs now")
                .id("about-running")
                .control(setting_value(step_name(*step), cx));
        }
        Some(Shown::Ready(version)) if state.is_waiting() => {
            let cancel = update.clone();
            let cancel = Button::new("about-cancel", "Cancel")
                .quiet()
                .on_click(move |_, _, cx| cancel.update(cx, |update, cx| update.cancel(cx)));
            let now = Button::new("about-restart-now", "Restart now").tip("Interrupts Claude").on_click(restart(true));
            return Line::new(format!("Version {version}"), update::WAITS)
                .id("about-waits")
                .control(setting_buttons([cancel, now]));
        }
        Some(Shown::Ready(version)) => {
            return Line::new(format!("Version {version}"), "Installed. Running tasks end first")
                .id("about-ready")
                .control(Button::new("about-restart", "Restart").on_click(restart(false)));
        }
        Some(Shown::Offered(version)) => {
            return Line::new(format!("Version {version}"), "Not installed yet")
                .id("about-offered")
                .wrong(known.failed.clone())
                .control(button("about-update", "Update", Update::take));
        }
        None => {}
    }
    if let Some(skipped) = &state.skipped {
        return Line::new(format!("Version {skipped}"), "It did not start").id("update-skipped").control(button(
            "update-again",
            "Try again",
            Update::try_again,
        ));
    }
    let settings = &cx.replica().settings.update;
    let line = |id: &'static str, said: String| Line::new("Look for updates", said).id(id);
    let line = if let Some(why) = &known.failed {
        line("update-failed", String::new()).wrong(Some(why.clone()))
    } else if let Some(at) = known.looked_at {
        let at = words::ago(cx.now(), at, cx.zone());
        line("update-latest", format!("You have the last version, checked {at}"))
    } else if settings.check_hours == 0 || settings.repo.is_empty() {
        line("update-off", "Off in the file of the settings".into())
    } else {
        line("update-auto", how_often(settings.check_hours))
    };
    line.control(button("update-check", "Check now", Update::ask))
}

fn how_often(hours: u32) -> String {
    match hours {
        1 => "The app looks every hour".into(),
        _ => format!("The app looks every {}", words::count(hours as usize, "hour")),
    }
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
