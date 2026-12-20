//! Where a conversation parts: the last message of Claude that it keeps, and the turns that go.

use crate::{Shared, checkpoints, not_found};
use core_logic::Fact;
use protocol::*;

/// The turns read at once when the app looks back for a message of Claude.
const PAGE: u32 = 64;
const OLD: &str = "An earlier version of the app wrote this part of the thread, and it did not keep the place of each \
                   answer of Claude. Go back to a later message, or start a new thread.";
const NO_ANSWER: &str = "Claude did not answer before this point, so there is no conversation to continue.";

/// Without `text`, the conversation keeps `turn`. With `text`, it goes back to before `turn`.
pub async fn rewind(
    engine: &Shared,
    thread: ThreadId,
    turn: TurnId,
    files: bool,
    text: Option<String>,
) -> Result<(), Refusal> {
    let target = engine.turn(&turn)?;
    if target.thread != thread {
        return Err(not_found("this turn is not in the thread"));
    }
    let first_gone = if text.is_none() { target.index + 1 } else { target.index };
    let gone = {
        let thread = thread.clone();
        engine.readers.with(move |reader| reader.turns_from(&thread, first_gone))?
    };
    let at = reply_before(engine, &thread, first_gone)?;
    // The checkpoint of the first turn that goes holds the files as they were when the kept conversation ended. Claude
    // resumes before the changes, so no note tells it of the files.
    if let Some(checkpoint) = gone.iter().find_map(|turn| turn.checkpoint.clone()).filter(|_| files) {
        checkpoints::put_back(engine, &checkpoint).await?;
    }
    let dropped = gone.into_iter().map(|turn| turn.id).collect();
    engine.brain.told(Fact::Rewound { thread, at, dropped, text }).await
}

pub async fn branch(engine: &Shared, id: ThreadId, thread: ThreadId, turn: TurnId) -> Result<(), Refusal> {
    let target = engine.turn(&turn)?;
    let at = reply_before(engine, &thread, target.index + 1)?
        .ok_or_else(|| Refusal::new(RefusalCode::WrongState, NO_ANSWER))?;
    engine.brain.told(Fact::Branched { id, thread, turn: target.index, at }).await
}

/// The last message of Claude before the turn `before`. `None` when no turn before it kept anything of Claude. A turn
/// that failed or stopped before any answer has nothing to keep, so the search goes on before it.
fn reply_before(engine: &Shared, thread: &ThreadId, mut before: u32) -> Result<Option<String>, Refusal> {
    loop {
        let page = {
            let thread = thread.clone();
            engine.readers.with(move |reader| reader.turns_before(&thread, before, PAGE))?
        };
        for turn in page.iter().filter(|turn| turn.origin.calls_claude()) {
            if let Some(reply) = &turn.reply {
                return Ok(Some(reply.clone()));
            }
            if turn.state == TurnState::Done {
                return Err(Refusal::new(RefusalCode::WrongState, OLD));
            }
        }
        match page.last() {
            Some(last) if page.len() == PAGE as usize => before = last.index,
            _ => return Ok(None),
        }
    }
}
