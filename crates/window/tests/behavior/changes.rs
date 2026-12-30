//! The files of the last turn: their line in the thread opens the diff of the turn in the panel, where a block leaves
//! its file. The thread notes it, and the note puts it back.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use demo::Demo;
use protocol::fixtures::{thread, turn};
use protocol::{Change, FileStat, Origin, ReportItem, ReportKind, Subject, Thread, ThreadStatus, Turn, TurnState};
use stage::Stage;
use ui::prelude::*;
use window::{Page, Shell, screens};

/// The thread of the main screen. Its last turn changed three files, and `db.ts` has a block at line 104.
const THREAD: &str = "th_bug";

fn last_turn(stage: &mut Stage) -> Turn {
    replica(stage, |replica| replica.open[&THREAD.into()].turns.values().last().cloned().unwrap())
}

#[test]
fn the_files_of_the_turn_open_its_diff_in_the_panel() {
    let mut stage = open("thread");
    assert!(is_there(&mut stage, ("turn-file", 0usize)), "the largest file of the turn");
    assert!(!is_there(&mut stage, ("revert-block", 104usize)), "no diff in the thread");

    stage.click("review-turn");
    stage.wait(EFFECT);
    assert!(shows_code(&mut stage));
    assert!(is_there(&mut stage, ("revert-block", 104usize)), "the blocks of the turn, each with its revert");
}

#[test]
fn a_block_leaves_its_file_and_its_note_puts_it_back() {
    let mut stage = open("thread");
    stage.click("review-turn");
    stage.wait(EFFECT);

    stage.hover(("line", 10usize));
    stage.click(("revert-block", 104usize));
    stage.wait(EFFECT);
    let note = last_turn(&mut stage);
    let Origin::Restored { block: Some(block), .. } = &note.origin else { panic!("{:?}", note.origin) };
    assert_eq!((block.path.as_str(), block.line, block.back), ("search/db.ts", 104, false));
    let back = ("back", note.index as usize);
    assert!(is_there(&mut stage, back), "the note in the thread can put the block back");
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("revert-block", 104usize)), "the block left the diff of the turn");

    stage.click(back);
    stage.wait(EFFECT);
    let again = last_turn(&mut stage);
    let Origin::Restored { block: Some(block), .. } = &again.origin else { panic!("{:?}", again.origin) };
    assert!(block.back, "the block is in its file again");
    assert!(!is_there(&mut stage, back), "only the last note on a block has a button");
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("revert-block", 104usize)), "the block is in the diff again");
}

#[test]
fn an_earlier_turn_has_only_the_size_of_its_changes() {
    let thread = Thread {
        workspace: "ws_support".into(),
        subjects: vec![Subject::Repo { repo: "repo_nodes".into() }],
        status: ThreadStatus::Idle,
        ..thread("th_two")
    };
    let mut demo = Demo::new();
    demo.put(Change::Thread(thread.clone()));
    for (index, path) in ["search/db.ts", "search/page.ts"].into_iter().enumerate() {
        demo.put(Change::Turn(Turn {
            state: TurnState::Done,
            report: vec![ReportItem::new(ReportKind::NotDone, "Tests not run", "They need Docker")],
            changed: vec![FileStat {
                repo: "repo_nodes".into(),
                path: path.into(),
                old_path: None,
                added: 32,
                removed: 1,
            }],
            checkpoint: Some(format!("cp_{index}").into()),
            ..turn(&format!("tu_{index}"), &thread, index as u32)
        }));
    }
    let mut stage = Stage::new(Look::default()).expect("a stage");
    stage.update(|cx| screens::install(demo, cx));
    let page = Page::Thread("th_two".into());
    stage.open(stage::SIZE, |window, cx| Shell::new(None, Some(page), window, cx)).expect("the window opens");
    stage.wait(ANSWER);

    assert!(is_there(&mut stage, "review-turn"), "the last turn has its files");
    assert!(!is_there(&mut stage, ("past-changes", 1usize)));
    stage.click(("past-changes", 0usize));
    stage.wait(EFFECT);
    assert!(shows_code(&mut stage));
}
