//! The parts of the settings.

use super::{Page, Screen};
use crate::go::Section;
use demo::Demo;
use protocol::Picture;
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
        screen("settings-pick", || Page::Settings(Section::Appearance), |stage| stage.click("text-size")),
        screen("settings-reviews", || Page::Settings(Section::Reviews), |_| {}),
        screen("settings-token", || Page::Settings(Section::Reviews), |stage| stage.click("token")),
        screen("settings-claude", || Page::Settings(Section::Claude), |_| {}),
        screen("settings-workspaces", || Page::Settings(Section::Workspaces), |stage| stage.click("remove")),
        screen("settings-workspace-look", || Page::Settings(Section::Workspaces), |stage| stage.click("look")),
        screen("workspaces", || Page::Thread("th_bug".into()), switcher),
        screen(
            "workspace-look",
            || Page::Thread("th_bug".into()),
            |stage| {
                switcher(stage);
                stage.click("change-look");
            },
        ),
        Screen {
            scene: pictures,
            steps: |stage| {
                switcher(stage);
                stage.click("change-look");
            },
            ..Screen::new("workspace-images", || Page::Thread("th_bug".into()), Vec::new())
        },
        screen("settings-appearance", || Page::Settings(Section::Appearance), |_| {}),
        screen("settings-maintainer", || Page::Settings(Section::Maintainer), |_| {}),
        screen("settings-engine", || Page::Settings(Section::Engine), |stage| stage.wait(ANSWER)),
        screen("settings-memory", || Page::Settings(Section::Memory), |stage| stage.wait(ANSWER)),
        screen("settings-about", || Page::Settings(Section::About), installed),
        screen("update", || Page::Thread("th_bug".into()), ready),
        screen(
            "update-waits",
            || Page::Thread("th_bug".into()),
            |stage| {
                ready(stage);
                stage.click("update-restart");
                stage.wait(ANSWER);
                stage.click("update-ready");
                stage.wait(ANSWER);
            },
        ),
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
            "update-later",
            || Page::Thread("th_bug".into()),
            |stage| {
                ready(stage);
                stage.click("update-later");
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

/// A release that its installer put in place, so it can look for its next version.
fn installed(stage: &mut Stage) {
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

/// The engine put a new version beside this one.
pub fn ready(stage: &mut Stage) {
    stage.update(|cx| crate::update::entity(cx).update(cx, |update, cx| update.pretend("2026.12.20.8", cx)));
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
