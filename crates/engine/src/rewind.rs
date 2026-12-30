//! Where a conversation parts: the last message of Claude that it keeps, and the turns that go.

use crate::{Shared, blocking, brief, checkpoints, not_found, prompt};
use core_logic::{Again, Fact};
use protocol::*;

/// The turns read at once when the app looks back for a message of Claude.
const PAGE: u32 = 64;
const OLD: &str = "An earlier version of the app wrote this part of the thread, and it did not keep the place of each \
                   answer of Claude. Go back to a later message, or start a new thread.";
const TOGETHER: &str = "Claude read two messages together here, so the conversation cannot part between them.";
const NO_ANSWER: &str = "Claude did not answer before this point, so there is no conversation to continue.";

/// Without `text`, the conversation keeps `turn`. With `text`, it goes back to before `turn`. The turns from `end` stay.
pub async fn rewind(
    engine: &Shared,
    thread: ThreadId,
    (turn, end): (TurnId, u32),
    files: bool,
    text: Option<String>,
) -> Result<(), Refusal> {
    let target = engine.turn(&turn)?;
    if target.thread != thread {
        return Err(not_found("this turn is not in the thread"));
    }
    let first_gone = if text.is_none() { target.index + 1 } else { target.index };
    let mut gone = {
        let thread = thread.clone();
        engine.readers.with(move |reader| reader.turns_from(&thread, first_gone))?
    };
    let is_place = |origin: &Origin| matches!(origin, Origin::Joined { .. } | Origin::Detached { .. });
    // The thread keeps its pull requests, so it keeps the notes about them.
    gone.retain(|turn| turn.index < end && !is_place(&turn.origin));
    let (at, known) = reply_before(engine, &thread, first_gone)?.unzip();
    // The checkpoint of the first turn that goes holds the files as they were when the kept conversation ended. Claude
    // resumes before the changes, so it knows these files. It does not know the ones that stay changed.
    let mut stay = Vec::new();
    let checkpoint = gone.iter().find_map(|turn| turn.checkpoint.clone());
    match checkpoint.clone().filter(|_| files) {
        Some(checkpoint) => drop(checkpoints::put_back(engine, &checkpoint).await?),
        None => {
            let touched = checkpoints::touched(engine, &thread, first_gone)?;
            // Without the checkpoint, nothing tells which files are back as they were.
            let changed = match checkpoint {
                Some(id) => checkpoints::still_changed(engine, &id, touched.clone()).await.unwrap_or(touched),
                None => touched,
            };
            stay.extend(changed.into_iter().map(|(repo, path)| LeftFile { turn: first_gone, repo, path }));
            stay.sort_by(|a, b| a.path.cmp(&b.path));
        }
    }
    // The message that told Claude about the files of an older cut can go too. Claude resumes before it.
    let is_untold = |file: &LeftFile| file.turn < first_gone && known.is_none_or(|known| known < file.turn);
    stay.extend(engine.thread(&thread)?.left.into_iter().filter(is_untold));
    let step = target.step.map(|key| {
        let starts = gone.iter().filter(|turn| turn.step.as_ref() == Some(&key)).count();
        (key, u32::try_from(starts).unwrap_or(u32::MAX))
    });
    let dropped = gone.into_iter().map(|turn| turn.id).collect();
    let next = text.map(|text| Again { text, attachments: target.attachments, step });
    // Claude resumes at its answer, so it does not know what a later message said, even one that stays in the thread.
    let (on, from, first_unknown) = (engine.clone(), thread.clone(), known.map_or(0, |turn| turn + 1));
    blocking(move || brief::forget_from(&on, &from, first_unknown)).await;
    engine.brain.told(Fact::Rewound { thread: thread.clone(), at, dropped, next, stay }).await?;
    // The process has the conversation from before the cut. The next message of the lane must not reach it.
    engine.sessions.reconfigure(&thread);
    Ok(())
}

pub async fn branch(engine: &Shared, id: ThreadId, thread: ThreadId, turn: TurnId) -> Result<(), Refusal> {
    let target = engine.turn(&turn)?;
    let (at, answered) = reply_before(engine, &thread, target.index + 1)?
        .ok_or_else(|| Refusal::new(RefusalCode::WrongState, NO_ANSWER))?;
    engine.brain.told(Fact::Branched { id, thread, turn: target.index, answered, at }).await
}

/// The last message of Claude before the turn `before`, with its turn. `None` when the conversation starts there. A turn
/// that failed or stopped before any answer has nothing to keep, so the search goes on before it.
fn reply_before(engine: &Shared, thread: &ThreadId, before: u32) -> Result<Option<(String, u32)>, Refusal> {
    // The turn at `before` tells if it joined the one before it.
    let (mut end, mut joined) = (before.saturating_add(1), false);
    loop {
        let page = {
            let thread = thread.clone();
            engine.readers.with(move |reader| reader.turns_before(&thread, end, PAGE))?
        };
        for turn in page.iter().filter(|turn| turn.origin.calls_claude()) {
            let joins = std::mem::replace(&mut joined, turn.during);
            if turn.index >= before {
                continue;
            }
            if let Some(reply) = &turn.reply {
                return Ok(Some((reply.clone(), turn.index)));
            }
            if prompt::cleared(turn) {
                return Ok(None);
            }
            // Claude Code answers some commands itself.
            if turn.state == TurnState::Done && !prompt::is_command(turn) {
                return Err(Refusal::new(RefusalCode::WrongState, if joins { TOGETHER } else { OLD }));
            }
        }
        match page.last() {
            Some(last) if page.len() == PAGE as usize => end = last.index,
            _ => return Ok(None),
        }
    }
}
