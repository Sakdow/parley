//! The threads of the sidebar: what a thread at work does, and the older threads that fold.

use crate::common::*;
use demo::Demo;
use protocol::fixtures::thread;
use protocol::*;
use stage::Stage;
use ui::prelude::*;
use window::{Page, Shell, screens};

fn shown(demo: Demo) -> Stage {
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(demo, cx));
    let page = Page::Thread("th_readme".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    stage.wait(ANSWER);
    stage
}

fn in_support(id: &str, title: &str) -> Thread {
    Thread { workspace: "ws_support".into(), title: title.into(), named: true, ..thread(id) }
}

#[test]
fn a_thread_says_which_agents_work_after_its_turn() {
    let mut demo = Demo::new();
    let agents = vec!["Structure".to_string(), "Craft".to_string()];
    demo.put(Change::Thread(Thread { launched: 3, agents, ..in_support("th_team", "Redesign") }));
    let mut stage = shown(demo);
    assert_eq!(label(&mut stage, text("thread-th_team")), "Redesign, 2 agents, 1 command");
}

#[test]
fn the_older_threads_fold_until_the_user_opens_them() {
    let mut demo = Demo::new();
    for index in 0..12 {
        let old = Thread { updated_at: Timestamp(index), ..in_support(&format!("th_old{index}"), "Old work") };
        demo.put(Change::Thread(old));
    }
    let mut stage = shown(demo);
    assert!(!is_there(&mut stage, text("thread-th_old0")), "the oldest thread folds");
    assert!(label(&mut stage, "older").contains("older threads"));
    stage.click("older");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, text("thread-th_old0")));
    assert!(!is_there(&mut stage, "older"));
}
