//! The card of the changes of the last turn: a block leaves its file and comes back, and the remarks on lines leave
//! in one message.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use crate::common::*;
use protocol::{Origin, Turn};

/// The thread of the main screen. Its last turn changed three files, and `db.ts` opens first with two blocks.
const THREAD: &str = "th_bug";

fn turns(stage: &mut stage::Stage) -> Vec<Turn> {
    replica(stage, |replica| replica.open[&THREAD.into()].turns.values().cloned().collect())
}

#[test]
fn a_block_leaves_its_file_and_comes_back() {
    let mut stage = open("thread");
    assert!(is_there(&mut stage, ("revert", 2usize)), "the second block of db.ts");

    stage.click(("revert", 2usize));
    stage.wait(EFFECT);
    let note = turns(&mut stage).into_iter().last().unwrap();
    let Origin::Restored { block: Some(block), .. } = note.origin else { panic!("{:?}", note.origin) };
    assert_eq!((block.path.as_str(), block.line, block.back), ("search/db.ts", 104, false));
    assert!(is_there(&mut stage, ("back", 2usize)), "the block shows as taken, with a button to bring it back");
    assert!(!is_there(&mut stage, ("revert", 2usize)));

    stage.click(("back", 2usize));
    stage.wait(EFFECT);
    assert!(is_there(&mut stage, ("revert", 2usize)), "the block is in its file again");
    assert!(!is_there(&mut stage, ("back", 2usize)));
}

#[test]
fn the_remarks_on_lines_leave_in_one_message() {
    let mut stage = open("thread");
    let before = turns(&mut stage).len();
    assert!(!is_there(&mut stage, "send-remarks"), "nothing to send yet");

    stage.click_in(("block", 1usize), 4usize);
    assert!(is_there(&mut stage, "remark-writer"));
    stage.write("Importe seulement ce qu’il faut.");
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("remark", 0usize)));
    assert!(!is_there(&mut stage, "remark-writer"), "the remark is ready and the writer closes");
    assert!(!is_there(&mut stage, "undo-turn"), "undoing the whole turn waits for the remarks to leave");

    stage.click_in(("block", 1usize), 6usize);
    stage.write("Un délai par défaut ?");
    stage.press("ctrl-enter");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, ("remark", 1usize)));

    stage.scroll("log", 12.);
    stage.click("send-remarks");
    stage.wait(ANSWER);
    let turns = turns(&mut stage);
    assert_eq!(turns.len(), before + 1, "one message for all the remarks");
    let text = &turns.last().unwrap().text;
    assert!(text.contains("- `search/db.ts`, ligne 5 : Importe seulement ce qu’il faut."), "{text}");
    assert!(text.contains("- `search/db.ts`, ligne 7 : Un délai par défaut ?"), "{text}");
    assert!(!is_there(&mut stage, ("remark", 0usize)), "the card forgets the remarks that left");
}

#[test]
fn escape_closes_an_empty_remark_and_keeps_a_written_one() {
    let mut stage = open("thread");
    stage.click_in(("block", 1usize), 2usize);
    stage.write("Pas fini");
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "remark-writer"), "a written remark stays open");

    stage.click("drop-writer");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "remark-writer"));
    stage.click_in(("block", 1usize), 2usize);
    stage.press("escape");
    stage.wait(ANSWER);
    assert!(!is_there(&mut stage, "remark-writer"), "an empty remark closes");
}
