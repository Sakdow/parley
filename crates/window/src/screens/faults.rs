//! The states of « Erreurs de l’app »: the list, one error, the studies and the link.

use super::{Page, Screen, settings_of, snapshot};
use demo::Demo;
use protocol::*;
use stage::Stage;
use std::time::Duration;
use ui::prelude::SharedString;

const PAUSE: Duration = Duration::from_millis(60);
/// Claude reads the place of the error.
const STUDY: Duration = Duration::from_millis(900);
/// The study is over.
const ENOUGH: Duration = Duration::from_secs(3);

const MEASURE: &str = "git.measure@crates/engine/src/lanes.rs";
const PANIC: &str = "panic@crates/window/src/panel/code/diff.rs:131";
const FORGE: &str = "forge.poll@crates/review/src/client.rs";
const MOVED: &str = "session.not_sent.not_found@crates/engine/src/effects.rs";

pub fn all() -> Vec<Screen> {
    let screen = |name, scene: fn() -> Demo, steps: fn(&mut Stage)| Screen {
        scene,
        steps,
        ..Screen::new(name, || Page::Faults, Vec::new())
    };
    vec![
        screen("faults-detail", Demo::new, |stage| open(stage, MEASURE)),
        screen("faults-crash", Demo::new, |stage| open(stage, PANIC)),
        screen("faults-outside", Demo::new, |stage| open(stage, MOVED)),
        screen("faults-ignored", Demo::new, |stage| {
            stage.click("ignored");
            stage.press("down");
            stage.press("down");
        }),
        screen("faults-studying", new_crash, |stage| stage.wait(STUDY)),
        screen("faults-study", new_crash, |stage| {
            stage.wait(STUDY);
            open(stage, PANIC);
        }),
        screen("faults-none-found", no_cure, |stage| {
            open(stage, PANIC);
            stage.wait(ENOUGH);
        }),
        Screen {
            scene: new_crash,
            steps: |stage| stage.wait(ENOUGH),
            ..Screen::new("faults-notice", || Page::Thread("th_spec".into()), Vec::new())
        },
        screen("faults-fixing", Demo::new, |stage| {
            open(stage, MEASURE);
            stage.click("fix");
            stage.wait(STUDY);
            stage.press("alt-left");
            stage.wait(PAUSE);
        }),
        screen("faults-new", paused, |stage| open(stage, FORGE)),
        screen("faults-unlinked", unlinked, |_| {}),
        screen("faults-unlinked-detail", unlinked, |stage| open(stage, FORGE)),
        screen("faults-empty", nothing, |_| {}),
        screen("faults-unlinked-empty", nothing_unlinked, |_| {}),
        screen("faults-many", many, |stage| {
            for _ in 0..24 {
                stage.press("down");
            }
        }),
    ]
}

fn open(stage: &mut Stage, fault: &str) {
    stage.click(SharedString::from(format!("fault-{fault}")));
    stage.wait(PAUSE);
}

fn change(demo: &mut Demo, id: &str, change: impl FnOnce(&mut Fault)) {
    let fault = snapshot(demo).faults.into_iter().find(|fault| fault.id.as_str() == id);
    if let Some(mut fault) = fault {
        change(&mut fault);
        demo.put(Change::Fault(fault));
    }
}

fn fresh(fault: &mut Fault) {
    (fault.state, fault.studied_at, fault.cure, fault.verdict) = (FaultState::New, None, None, None);
}

/// Claude starts to study the error as soon as the settings change.
fn new_crash() -> Demo {
    let mut demo = Demo::new();
    change(&mut demo, PANIC, fresh);
    demo
}

fn no_cure() -> Demo {
    let mut demo = new_crash();
    demo.twist.no_cure = true;
    demo
}

fn paused() -> Demo {
    let mut demo = Demo::new();
    let mut settings = settings_of(&mut demo);
    if let Some(maintainer) = &mut settings.maintainer {
        maintainer.on = false;
    }
    demo.put(Change::Settings(settings.into()));
    change(&mut demo, FORGE, fresh);
    demo
}

fn unlinked() -> Demo {
    let mut demo = Demo::new();
    let faults: Vec<_> = snapshot(&mut demo).faults.into_iter().map(|fault| fault.id).collect();
    for id in &faults {
        change(&mut demo, id.as_str(), fresh);
    }
    unlink(&mut demo);
    demo
}

fn unlink(demo: &mut Demo) {
    let settings = Settings { maintainer: None, ..settings_of(demo) };
    demo.put(Change::Settings(settings.into()));
}

fn nothing() -> Demo {
    let mut demo = Demo::new();
    for fault in snapshot(&mut demo).faults {
        demo.put(Change::FaultGone(fault.id));
    }
    demo
}

fn nothing_unlinked() -> Demo {
    let mut demo = nothing();
    unlink(&mut demo);
    demo
}

/// More errors than the page can hold, with a long message and a long path.
fn many() -> Demo {
    let mut demo = Demo::new();
    let Some(known) = snapshot(&mut demo).faults.into_iter().find(|fault| fault.id.as_str() == MEASURE) else {
        return demo;
    };
    for index in 0..240_u32 {
        let last = FaultReport {
            code: format!("store.part{index}.write"),
            message: format!(
                "The store did not write the part {index} of the thread that the user reads at this moment"
            ),
            file: format!("crates/store/src/parts/thread/history/part{index}.rs"),
            at: Timestamp(known.last.at.0 - i64::from(index) * 3_600_000),
            ..known.last.clone()
        };
        let state = if index % 9 == 0 { FaultState::Ignored } else { FaultState::Studied };
        let cure = known.cure.clone().filter(|_| index % 4 == 0);
        demo.put(Change::Fault(Fault {
            id: last.id(),
            count: u64::from(index * 37 + 1),
            last,
            state,
            cure,
            ..known.clone()
        }));
    }
    demo
}
