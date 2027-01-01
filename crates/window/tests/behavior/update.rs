//! The restart for a new version. The message and the line of Settings, About after a version that did not start.

use crate::{common::*, engine::Engine};
use demo::Demo;
use protocol::{Change, Thread, ThreadStatus};
use stage::Stage;
use window::{Page, screens};

#[test]
fn an_update_that_did_not_start_says_it_until_the_user_closes_it() {
    let mut stage = open("update-undone");
    assert!(stage.find("undone-view").is_some(), "the window that opens again says it");
    stage.click("undone-close");
    stage.wait(ANSWER);
    assert!(stage.find("undone-view").is_none(), "close ends the message");
}

#[test]
fn view_opens_about_where_try_again_looks_for_the_version_again() {
    let mut stage = open("update-undone");
    stage.click("undone-view");
    stage.wait(ANSWER);
    assert!(stage.find("undone-view").is_none(), "the message goes once it is read");
    assert!(stage.find("update-skipped").is_some(), "About names the version that did not start");
    stage.click("update-again");
    stage.wait(ANSWER);
    assert!(stage.find("update-skipped").is_none(), "the updates take the version again");
    assert!(stage.find("update-latest").is_some(), "the engine looked at once");
}

#[test]
fn a_restart_waits_for_the_end_of_the_work_of_claude() {
    let (engine, mut stage) = Engine::open(Demo::new(), Page::Thread("th_bug".into()));
    screens::ready(&mut stage);
    assert_eq!(label(&mut stage, "update-ready"), "Update ready");
    stage.click("update-restart");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "update-ready"), "Restart pending", "the threads of the demo work");

    stage.click("update-ready");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "update-now"), "the user can restart without the wait");
    assert!(!is_there(&mut stage, "update-restart"));

    end_the_work(&engine, &mut stage);
    // The test is not an installation, so no new window opens and the message proposes the restart again.
    assert_eq!(label(&mut stage, "update-ready"), "Update ready");
    assert!(is_there(&mut stage, "update-restart"), "the wait ended with the work");
}

#[test]
fn the_user_cancels_a_restart_that_waits() {
    let mut stage = open("update-waits");
    stage.click("update-cancel");
    stage.wait(ANSWER);
    assert_eq!(label(&mut stage, "update-ready"), "Update ready");
    assert!(is_there(&mut stage, "update-restart"));
}

/// Each thread ends its turn and its commands.
fn end_the_work(engine: &Engine, stage: &mut Stage) {
    let threads: Vec<Thread> = replica(stage, |replica| replica.threads.values().cloned().collect());
    for thread in threads {
        engine.put(stage, Change::Thread(Thread { status: ThreadStatus::Idle, launched: 0, ..thread }));
    }
    stage.wait(EFFECT);
}
