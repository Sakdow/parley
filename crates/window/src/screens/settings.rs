//! The parts of the settings.

use super::{Page, Screen};
use crate::go::Section;
use demo::Demo;
use protocol::{Picture, SettingsProblem};
use stage::Stage;
use std::{path::PathBuf, time::Duration};
use ui::Edition;

const ANSWER: Duration = Duration::from_millis(60);

pub fn all() -> Vec<Screen> {
    let screen =
        |name, page: fn() -> Page, steps: fn(&mut Stage)| Screen { steps, ..Screen::new(name, page, Vec::new()) };
    vec![
        screen("settings-notifications", || Page::Settings(Section::Notifications), |_| {}),
        screen("settings-steps", || Page::Settings(Section::Steps), |_| {}),
        screen("settings-keys", || Page::Settings(Section::Keys), |_| {}),
        screen("settings-pick", || Page::Settings(Section::Claude), |stage| stage.click("model")),
        screen("settings-find", || Page::Settings(Section::Appearance), |stage| find(stage, "text")),
        screen("settings-find-none", || Page::Settings(Section::Appearance), |stage| find(stage, "zzzz")),
        screen("settings-reviews", || Page::Settings(Section::Reviews), |_| {}),
        screen("settings-token", || Page::Settings(Section::Reviews), |stage| stage.click("token")),
        screen("settings-claude", || Page::Settings(Section::Claude), |_| {}),
        screen("settings-workspaces", || Page::Settings(Section::Workspaces), |_| {}),
        screen(
            "settings-workspaces-end",
            || Page::Settings(Section::Workspaces),
            |stage| {
                stage.reach("section", "remove");
                stage.scroll("section", 60.);
                stage.click("remove");
            },
        ),
        Screen {
            scene: pictures,
            ..Screen::new("settings-workspaces-picture", || Page::Settings(Section::Workspaces), Vec::new())
        },
        screen("workspaces", || Page::Thread("th_bug".into()), switcher),
        screen("settings-appearance", || Page::Settings(Section::Appearance), |_| {}),
        Screen {
            scene: wrong_file,
            ..Screen::new("settings-wrong-file", || Page::Settings(Section::Appearance), Vec::new())
        },
        screen("settings-maintainer", || Page::Settings(Section::Maintainer), |_| {}),
        screen("settings-engine", || Page::Settings(Section::Engine), |stage| stage.wait(ANSWER)),
        screen("settings-memory", || Page::Settings(Section::Memory), |stage| stage.wait(ANSWER)),
        screen("settings-about", || Page::Settings(Section::About), installed),
        screen("update-undone", || Page::Thread("th_bug".into()), undone),
        screen(
            "settings-about-skipped",
            || Page::Thread("th_bug".into()),
            |stage| {
                undone(stage);
                stage.click("undone-view");
                stage.wait(ANSWER);
            },
        ),
        screen(
            "settings-about-dev",
            || Page::Settings(Section::About),
            |stage| {
                stage.update(|cx| {
                    cx.set_global(Edition::Dev);
                    cx.refresh_windows();
                });
                stage.wait(ANSWER);
            },
        ),
        Screen {
            scene: large_text,
            ..Screen::new("settings-large-text", || Page::Settings(Section::Notifications), Vec::new())
        },
    ]
}

fn large_text() -> Demo {
    let mut demo = Demo::new();
    let settings = protocol::Settings { text_size: 1.16, ..super::settings_of(&mut demo) };
    demo.put(protocol::Change::Settings(settings.into()));
    demo
}

/// Support shows two pictures of the user. The one of the band is zoomed and moved.
fn pictures() -> Demo {
    let mut demo = Demo::new();
    let picture =
        |name: &str| Picture::new(PathBuf::from(format!("{}/../demo/assets/{name}", env!("CARGO_MANIFEST_DIR"))));
    let workspaces = super::snapshot(&mut demo).workspaces;
    for mut workspace in workspaces.into_iter().filter(|workspace| workspace.id == "ws_support".into()) {
        workspace.look.band_image = Some(Picture { zoom: 120, y: -6, ..picture("dunes.svg") });
        workspace.look.emblem_image = Some(picture("mark.svg"));
        demo.put(protocol::Change::Workspace(workspace));
    }
    demo
}

/// The user wrote the settings file, and it has an error.
fn wrong_file() -> Demo {
    let mut demo = Demo::new();
    let reason = "expected `,` or `}` at line 4 column 3".into();
    demo.twist.wrong_file = Some(SettingsProblem::NotReadable { reason });
    demo
}

/// A search over all the pages.
fn find(stage: &mut Stage, text: &str) {
    stage.click("settings-find");
    stage.write(text);
    stage.wait(ANSWER);
}

/// A release that its installer put in place, so it can look for its next version.
pub fn installed(stage: &mut Stage) {
    stage.update(|cx| crate::update::entity(cx).update(cx, |update, cx| update.pretend_installed(cx)));
    stage.wait(ANSWER);
}

/// A new version did not start, and the launcher opened this one again.
fn undone(stage: &mut Stage) {
    stage.update(|cx| crate::update::entity(cx).update(cx, |update, cx| update.pretend_undone("2026.12.21.3", cx)));
    stage.wait(ANSWER);
}

/// A restart started the new window, and this one waits until the new one is on the screen.
pub fn restarting(stage: &mut Stage) {
    stage.update(|cx| crate::update::entity(cx).update(cx, |update, cx| update.pretend_restarting(cx)));
    stage.wait(ANSWER);
}

/// The list of workspaces under the band. A narrow window opens its sidebar first.
fn switcher(stage: &mut Stage) {
    if stage.find("workspace").is_none() {
        stage.click("toggle-sidebar");
        stage.wait(ANSWER);
    }
    stage.click("workspace");
}
