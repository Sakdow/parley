//! What each conversation read of its subject, on the disk. The commit of a pull request or the mark of a ticket.

use super::Moment;
use crate::{Engine, files::replace};
use protocol::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Read {
    /// The turn whose message has it.
    turn: u32,
    /// Empty when Claude does not have the subject any more, for example after a compaction.
    what: String,
    /// What it had just before, if it lost the subject in the turn that read it.
    #[serde(default)]
    lost: String,
}

fn file(engine: &Engine, thread: &ThreadId) -> PathBuf {
    engine.options.folder.join("briefs").join(format!("{thread}.json"))
}

/// The folder of the files that came with the subject of a conversation. Claude can read it without a question.
pub fn attached(engine: &Engine, thread: &ThreadId) -> PathBuf {
    engine.options.folder.join("briefs").join(thread.as_str())
}

/// The same folders of the conversations that this one copies. The copied messages name files there.
pub fn attached_before(engine: &Engine, thread: &Thread) -> Vec<PathBuf> {
    let mut folders = Vec::new();
    let mut from = thread.branched_from.clone();
    while let Some(copied) = from {
        folders.push(attached(engine, &copied.thread));
        from = engine.thread(&copied.thread).ok().and_then(|thread| thread.branched_from);
    }
    folders.retain(|folder| folder.is_dir());
    folders
}

fn load(engine: &Engine, thread: &ThreadId) -> Vec<Read> {
    std::fs::read(file(engine, thread)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

fn store(engine: &Engine, thread: &ThreadId, reads: &[Read]) {
    let written = serde_json::to_vec(reads).map_err(std::io::Error::from);
    if let Err(error) = written.and_then(|bytes| replace(&file(engine, thread), &bytes)) {
        // The next message gives the whole subject again.
        tracing::warn!(%error, "what a conversation read was not written");
    }
}

/// What Claude knows of the subject before the turn `before`, with the messages that are on their way. `None` when it
/// knows nothing.
pub fn last(engine: &Engine, thread: &Thread, before: u32, moment: &Moment) -> Option<String> {
    moment.on_its_way.clone().or_else(|| written(engine, thread, before)).filter(|what| !what.is_empty())
}

fn written(engine: &Engine, thread: &Thread, before: u32) -> Option<String> {
    let (mut thread, mut before) = (thread.clone(), before);
    loop {
        if let Some(read) = load(engine, &thread.id).into_iter().rfind(|read| read.turn < before) {
            return Some(read.what);
        }
        let from = thread.branched_from.take()?;
        (thread, before) = (engine.thread(&from.thread).ok()?, from.answered.unwrap_or(from.turn) + 1);
    }
}

/// What Claude knew before it lost its conversation, for example in a compaction.
pub fn lost(engine: &Engine, thread: &Thread, before: u32) -> Option<String> {
    let reads = load(engine, &thread.id).into_iter().filter(|read| read.turn < before);
    let mut known = reads.map(|read| if read.what.is_empty() { read.lost } else { read.what });
    known.rfind(|what| !what.is_empty())
}

pub fn keep(engine: &Engine, thread: &ThreadId, turn: u32, what: String) {
    let mut reads = load(engine, thread);
    let same = reads.iter().rfind(|read| read.turn == turn && !read.what.is_empty());
    let lost = same.filter(|_| what.is_empty()).map(|read| read.what.clone()).unwrap_or_default();
    reads.retain(|read| read.turn < turn);
    reads.push(Read { turn, what, lost });
    store(engine, thread, &reads);
}

/// The conversation goes back to before the turn `from`.
pub fn forget_from(engine: &Engine, thread: &ThreadId, from: u32) {
    let mut reads = load(engine, thread);
    let count = reads.len();
    reads.retain(|read| read.turn < from);
    if reads.len() != count {
        store(engine, thread, &reads);
    }
}

pub fn forget(engine: &Engine, thread: &ThreadId) {
    let _ = std::fs::remove_file(file(engine, thread));
    let _ = std::fs::remove_dir_all(attached(engine, thread));
}
