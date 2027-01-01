//! A conversation where Claude stopped before the end of its turn.

use crate::{common::*, engine::Engine};
use demo::Demo;
use protocol::{Change, Command, Refusal, RefusalCode, ThreadId, Turn, TurnFailure};
use stage::Stage;
use window::Page;

const THREAD: &str = "th_chairs";

fn stopped() -> (Engine, Stage) {
    Engine::open(Demo::stopped_alone(), Page::Thread(THREAD.into()))
}

/// The engine did not send the last message, for this reason.
fn not_sent(engine: &Engine, stage: &mut Stage, code: RefusalCode) {
    let last: Option<Turn> = replica(stage, |replica| replica.open.get(&ThreadId::from(THREAD))?.last_turn().cloned());
    let last = last.expect("the turn that failed");
    let failure = Some(TurnFailure::NotSent(Refusal::new(code, "The disk is full.")));
    engine.put(stage, Change::Turn(Turn { failure, ..last }));
}

#[test]
fn a_turn_that_claude_code_stopped_goes_on() {
    let (engine, mut stage) = stopped();
    assert_eq!(label(&mut stage, "resume"), "Resume");
    stage.click("resume");
    stage.wait(EFFECT);
    assert_eq!(engine.heard.borrow().last(), Some(&Command::Resume { thread: THREAD.into() }));
    assert!(!is_there(&mut stage, "resume"), "Claude works again");
}

#[test]
fn a_message_that_did_not_leave_leaves_again() {
    let (engine, mut stage) = stopped();
    not_sent(&engine, &mut stage, RefusalCode::Failed);
    assert_eq!(label(&mut stage, "resume"), "Send again");
    not_sent(&engine, &mut stage, RefusalCode::NotFound);
    assert!(!is_there(&mut stage, "resume"), "the card of the folder has the way out");
}
