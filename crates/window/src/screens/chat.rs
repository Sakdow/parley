//! The states of a conversation that the main screens do not show.

use super::{Page, Screen};
use demo::Demo;
use std::time::Duration;

const PAUSE: Duration = Duration::from_millis(60);
/// The demo answers a command after 300 ms.
const EFFECT: Duration = Duration::from_millis(400);

pub fn all() -> Vec<Screen> {
    let mut all = talk();
    all.extend(team());
    all
}

fn screen(name: &'static str, scene: fn() -> Demo, page: fn() -> Page) -> Screen {
    Screen { scene, ..Screen::new(name, page, Vec::new()) }
}

fn team() -> Vec<Screen> {
    vec![
        Screen {
            steps: |stage| {
                stage.click(("team", 0usize));
                stage.wait(EFFECT);
            },
            ..screen("chat-team", Demo::team, || Page::Thread("th_team".into()))
        },
        Screen {
            steps: |stage| {
                stage.click(("team", 0usize));
                stage.wait(EFFECT);
                stage.click("agent-call_tests");
                stage.wait(EFFECT);
            },
            ..screen("chat-agent", Demo::team, || Page::Thread("th_team".into()))
        },
        Screen {
            steps: |stage| {
                stage.click(("team", 0usize));
                stage.wait(EFFECT);
                stage.click("agent-call_map");
                stage.wait(EFFECT);
            },
            ..screen("chat-agent-ended", Demo::team, || Page::Thread("th_team".into()))
        },
    ]
}

fn talk() -> Vec<Screen> {
    vec![
        screen("chat-letter", Demo::letter, || Page::Thread("th_letter".into())),
        screen("chat-signed-out", Demo::signed_out, || Page::Thread("th_chairs".into())),
        screen("chat-stopped-alone", Demo::stopped_alone, || Page::Thread("th_chairs".into())),
        screen("chat-question", Demo::trip, || Page::Thread("th_trip".into())),
        Screen {
            steps: |stage| {
                stage.right_click("thread-th_readme");
                stage.wait(PAUSE);
            },
            ..screen("chat-row-menu", Demo::new, || Page::Thread("th_bug".into()))
        },
        screen("chat-moved", Demo::moved, || Page::Thread("th_moved".into())),
        screen("chat-live", Demo::live, || Page::Thread("th_live".into())),
        screen("chat-queued", Demo::queued, || Page::Thread("th_live".into())),
        Screen {
            steps: |stage| stage.click("remote"),
            ..screen("chat-remote", Demo::remote, || Page::Thread("th_remote".into()))
        },
        Screen {
            steps: |stage| stage.click(("queued-edit", 0usize)),
            ..screen("chat-queued-edit", Demo::queued, || Page::Thread("th_live".into()))
        },
        screen("chat-waits", Demo::waits, || Page::Thread("th_waits".into())),
        screen("chat-failed", Demo::failed_command, || Page::Thread("th_failed".into())),
        Screen {
            steps: |stage| {
                stage.click(("work", 1usize));
                stage.wait(PAUSE);
                (0..3usize).for_each(|step| stage.click(("step", step)));
                stage.wait(EFFECT);
            },
            ..screen("chat-read", Demo::read_files, || Page::Thread("th_read".into()))
        },
        Screen {
            steps: |stage| {
                stage.click(("work", 1usize));
                stage.wait(PAUSE);
                stage.click(("step", 2usize));
                stage.wait(EFFECT);
                stage.click("whole");
                stage.wait(EFFECT);
            },
            ..screen("chat-read-long", Demo::read_files, || Page::Thread("th_read".into()))
        },
        screen("chat-draft-waits", Demo::drafted, || Page::Thread("th_bug".into())),
        screen("chat-draft", Demo::drafted, || Page::Thread("th_readme".into())),
        screen("chat-plan", Demo::proposed_plan, || Page::Thread("th_plan".into())),
        screen("chat-code", Demo::new, || Page::Thread("th_spec".into())),
        screen("chat-long", Demo::long, || Page::Thread("th_long".into())),
        Screen {
            steps: |stage| {
                stage.press("ctrl-f");
                stage.write("page");
                stage.wait(PAUSE);
            },
            ..screen("chat-find", Demo::new, || Page::Thread("th_bug".into()))
        },
        Screen {
            steps: |stage| stage.click("plan-toggle"),
            ..screen("chat-live-plan", Demo::live, || Page::Thread("th_live".into()))
        },
        Screen {
            steps: |stage| {
                stage.click("review-turn");
                stage.wait(EFFECT);
            },
            ..screen("chat-turn-diff", Demo::new, || Page::Thread("th_bug".into()))
        },
        Screen {
            steps: |stage| {
                stage.click("review-turn");
                stage.wait(EFFECT);
                stage.hover(("line", 10usize));
                stage.click(("revert-block", 104usize));
                stage.wait(EFFECT);
            },
            ..screen("chat-block-reverted", Demo::new, || Page::Thread("th_bug".into()))
        },
        Screen {
            steps: |stage| {
                stage.scroll("log", -400.);
                stage.hover(("you", 0usize));
                stage.click(("message-menu", 0usize));
                stage.wait(PAUSE);
            },
            ..screen("chat-menu", Demo::new, || Page::Thread("th_bug".into()))
        },
        Screen {
            steps: |stage| {
                stage.scroll("log", -400.);
                stage.hover(("you", 1usize));
                stage.click(("message-menu", 1usize));
                stage.press("e");
                stage.write(" Keep the text of short pages as is.");
                stage.wait(PAUSE);
            },
            ..screen("chat-edit", Demo::new, || Page::Thread("th_bug".into()))
        },
        Screen {
            steps: |stage| {
                stage.scroll("log", -400.);
                stage.right_click(("you", 0usize));
                stage.press("r");
                stage.wait(PAUSE);
            },
            ..screen("chat-resume", Demo::new, || Page::Thread("th_bug".into()))
        },
        Screen {
            steps: |stage| {
                stage.scroll("log", -400.);
                stage.right_click(("you", 0usize));
                stage.press("n");
                stage.wait(EFFECT);
            },
            ..screen("chat-branch", Demo::new, || Page::Thread("th_bug".into()))
        },
    ]
}
