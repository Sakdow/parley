//! What Claude does not know when a message leaves: the events of the thread since the last message that it read, and the
//! exchanges of a conversation that Claude Code lost.

use super::written;
use crate::{Engine, Shared, brief, forge};
use prompts::Values;
use protocol::*;
use std::{collections::HashSet, fmt::Write as _};

/// The turns that a search for the last message reads at once.
const PAGE: u32 = 32;
/// The same for the exchanges, which come with all their steps.
const RECAP_PAGE: u32 = 8;
/// The bytes of the exchanges that a new conversation receives.
const RECAP: usize = 60_000;
/// The commands that end the conversation.
const CLEAR: [&str; 3] = ["clear", "new", "reset"];
/// The other commands that Claude Code runs itself. Claude does not read their message, so a note waits for the next
/// one.
const LOCAL: [&str; 15] = [
    "color",
    "compact",
    "config",
    "context",
    "cost",
    "effort",
    "fast",
    "import",
    "mcp",
    "model",
    "reload-plugins",
    "rename",
    "settings",
    "stats",
    "usage",
];

/// With `recap`, Claude Code lost the conversation, and the text has its exchanges. It ends with an empty line, if it is
/// not empty.
pub async fn text(engine: &Shared, thread: &Thread, turn: &Turn, recap: bool) -> Result<String, Refusal> {
    let mut text = if recap { exchanges(engine, thread, turn)? } else { String::new() };
    // A message of the Claude app goes to Claude without the app, so it never counts as the one that has the notes.
    if takes_notes(turn) {
        text.push_str(&notes(engine, thread, turn, recap).await?);
    }
    Ok(text)
}

pub fn is_command(turn: &Turn) -> bool {
    !turn.command().is_empty()
}

/// The message ends the conversation, and Claude does not read it.
pub fn clears(turn: &Turn) -> bool {
    CLEAR.contains(&turn.command())
}

/// The conversation starts after this turn.
pub fn cleared(turn: &Turn) -> bool {
    clears(turn) && turn.state == TurnState::Done
}

/// Claude Code runs the message itself, and Claude does not read it.
pub fn is_local(turn: &Turn) -> bool {
    clears(turn) || LOCAL.contains(&turn.command())
}

/// Claude reads this message, and the app writes it.
pub fn takes_notes(turn: &Turn) -> bool {
    turn.origin.calls_claude() && !matches!(turn.origin, Origin::Background | Origin::Remote) && !is_local(turn)
}

fn was_read(turn: &Turn) -> bool {
    turn.state.is_open() || turn.has_read(turn.state == TurnState::Done)
}

/// What happened in the thread that Claude does not know, the newest first.
#[derive(Default)]
struct Events {
    list: Vec<Origin>,
    /// Claude read no message of the thread. In a copy, it does not know that it is in a copy.
    first: bool,
}

/// The events since the last message that had the notes. A `new` conversation, and one that the user cleared, does not
/// know the older reviews that are still in the thread either.
fn events(engine: &Engine, thread: &ThreadId, mut before: u32, mut new: bool) -> Result<Events, Refusal> {
    let mut events = Events { first: true, ..Events::default() };
    loop {
        let page = {
            let thread = thread.clone();
            engine.readers.with(move |reader| reader.turns_before(&thread, before, PAGE))?
        };
        let last = page.last().map(|turn| turn.index).filter(|_| page.len() == PAGE as usize);
        for turn in page {
            if cleared(&turn) || takes_notes(&turn) && was_read(&turn) {
                new |= cleared(&turn);
                events.first = false;
                if !new {
                    return Ok(events);
                }
            } else if let Origin::Joined { pull } = &turn.origin
                && !events.first
            {
                let stays = engine.pull(pull).is_ok_and(|pull| pull.review.joined.as_ref() == Some(thread));
                if stays && !events.list.contains(&turn.origin) {
                    events.list.push(turn.origin);
                }
            } else if events.first && !turn.origin.calls_claude() {
                events.list.push(turn.origin);
            }
        }
        match last {
            Some(last) => before = last,
            None => return Ok(events),
        }
    }
}

/// The blocks that are out of their files now. `recent` has the newest first, so the first word on a block wins.
fn taken_blocks(recent: &[Origin]) -> String {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for origin in recent {
        let Origin::Restored { block: Some(block), .. } = origin else { continue };
        if seen.insert((&block.repo, &block.path, block.line)) && !block.back {
            let around = if block.context.is_empty() { String::new() } else { format!(" ({})", block.context) };
            out.push(format!("`{}:{}`{around}", block.path, block.line));
        }
    }
    out.reverse();
    out.join(", ")
}

/// A message that left before this one has the files that stay changed. The thread forgets them at the end of its turn.
fn is_told(engine: &Engine, turn: &Turn) -> bool {
    let has_them = |other: &Turn| other.thread == turn.thread && other.index < turn.index && takes_notes(other);
    engine.state().turns.values().any(|other| has_them(other) && other.sent && other.state.is_open())
}

/// What happened in the thread since the last message. Claude did not see it.
async fn notes(engine: &Shared, thread: &Thread, turn: &Turn, recap: bool) -> Result<String, Refusal> {
    let Events { list: recent, first } = events(engine, &thread.id, turn.index, recap || thread.session.is_none())?;
    let name = |pull: &PullId| engine.pull(pull).map(|p| format!("{}#{}", p.slug, p.number)).ok();
    let list =
        |of: &dyn Fn(&Origin) -> Option<String>| recent.iter().rev().filter_map(of).collect::<Vec<_>>().join(", ");
    let joined = list(&|origin| match origin {
        Origin::Joined { pull } => name(pull),
        _ => None,
    });
    let detached = list(&|origin| match origin {
        Origin::Detached { pull } => name(pull),
        _ => None,
    });
    let restored: u32 =
        recent.iter().map(|o| if let Origin::Restored { files, block: None, .. } = o { *files } else { 0 }).sum();
    let restored = if restored > 0 { restored.to_string() } else { String::new() };
    let blocks = taken_blocks(&recent);
    let unseen = if is_told(engine, turn) { &[][..] } else { &thread.unseen };
    let unseen = unseen.iter().map(|file| format!("`{file}`")).collect::<Vec<_>>().join(", ");
    let copy = thread.branched_from.as_ref().filter(|_| first);
    if copy.is_none() && [&joined, &detached, &restored, &blocks, &unseen].into_iter().all(String::is_empty) {
        return Ok(String::new());
    }
    let copied_review = copy.and_then(|from| name(from.pull.as_ref()?));
    let copied_ticket = copy.and_then(|from| {
        let state = engine.state();
        let work = state.works.get(from.work.as_ref()?)?;
        state.tickets.get(&work.ticket).map(|ticket| ticket.key.clone())
    });
    let (mut remarks, mut unread, mut seen) = (String::new(), Vec::new(), HashSet::new());
    for origin in &recent {
        let Origin::Joined { pull } = origin else { continue };
        let Ok(pull) = engine.pull(pull) else { continue };
        let is_here = pull.review.joined.as_ref() == Some(&thread.id) && seen.insert(pull.id.clone());
        // The message of a correction has the place itself, and it is about one problem only.
        if !is_here || matches!(turn.origin, Origin::Fix { .. }) {
            continue;
        }
        remarks.push_str(&format!("{}\n\n", brief::place(engine, thread, &pull).await?.trim()));
        // On a pull request of the user, the work is to answer what the other people wrote.
        if pull.mine && (pull.remarks > 0 || pull.state == PullState::Open) {
            let read = async {
                let discussion = forge::discussion(engine, &pull).await?;
                let request = forge::treat(engine, Some(&thread.id), &pull, &discussion, true).await?;
                if turn.text.ends_with(&request) {
                    return Ok(None);
                }
                forge::treat(engine, Some(&thread.id), &pull, &discussion, false).await.map(Some)
            };
            match read.await {
                Ok(None) => {}
                Ok(Some(text)) => remarks.push_str(&format!("{text}\n\n")),
                Err(refusal) => {
                    tracing::info!(%refusal, "the remarks of a pull request are not in the message");
                    unread.push(format!("{}#{}", pull.slug, pull.number));
                }
            }
        }
    }
    let values = Values::default()
        .with("joined", joined)
        .with("detached", detached)
        .with("restored", restored)
        .with("blocks", blocks)
        .with("unseen", unseen)
        .with("unread", unread.join(", "))
        .flag("copy", copy.is_some())
        .with("copied_review", copied_review.unwrap_or_default())
        .with("copied_ticket", copied_ticket.unwrap_or_default());
    Ok(engine.write(&prompts::NOTE, engine.scope(thread).as_deref(), &values)? + "\n\n" + &remarks)
}

/// The exchanges of the thread before `turn`, the newest whole ones that fit. A new thread that continues another one
/// has the ones of the other thread too.
fn exchanges(engine: &Engine, thread: &Thread, turn: &Turn) -> Result<String, Refusal> {
    let (mut source, mut before) = (thread.clone(), turn.index);
    let (mut newest, mut left, mut cut) = (Vec::new(), RECAP, false);
    'all: loop {
        let page = {
            let source = source.clone();
            engine.readers.with(move |reader| reader.thread_page(source, Some(before), RECAP_PAGE))?
        };
        for earlier in page.turns.iter().rev().filter(|earlier| earlier.origin.calls_claude()) {
            if cleared(earlier) {
                break 'all;
            }
            let parts = exchange(engine, earlier, &page.steps);
            let size: usize = parts.iter().map(|(_, text)| text.len()).sum();
            if size > left && !newest.is_empty() {
                cut = true;
                break 'all;
            }
            // Only the last exchange can be too long alone. It keeps the two ends of each text.
            let limit = if size > left { left / parts.len().max(1) } else { usize::MAX };
            left = left.saturating_sub(size);
            newest.extend(parts.into_iter().rev().map(|(tag, text)| tagged(tag, &ends(&text, limit))));
        }
        match (page.more, page.turns.first(), source.branched_from) {
            (true, Some(first), _) => (source, before) = (page.thread, first.index),
            (_, _, Some(from)) => match engine.thread(&from.thread) {
                Ok(older) => (source, before) = (older, from.turn + 1),
                Err(_) => {
                    cut = true;
                    break;
                }
            },
            _ => break,
        }
    }
    if newest.is_empty() {
        return Ok(String::new());
    }
    newest.reverse();
    let values = Values::default().with("turns", newest.join("\n")).flag("cut", cut);
    Ok(engine.write(&prompts::RECAP, engine.scope(thread).as_deref(), &values)? + "\n\n")
}

/// The message of a turn, then what Claude said. A part without text is not there.
fn exchange(engine: &Engine, turn: &Turn, steps: &[Step]) -> Vec<(&'static str, String)> {
    let said = steps.iter().filter_map(|step| match &step.body {
        StepBody::Say { text, parent: None } if step.turn == turn.id => Some(text.trim()),
        _ => None,
    });
    let said = said.collect::<Vec<_>>().join("\n\n");
    // A repository that left the app has no place any more, and the words of the user stay.
    let asked = match &turn.origin {
        Origin::You => written(engine, turn, true).unwrap_or_else(|_| turn.text.clone()),
        _ => turn.text.clone(),
    };
    let (from, asked) = match &turn.origin {
        Origin::Fresh { .. } => ("summary", asked),
        // The turn of a pass has the title of the pull request, which someone else wrote.
        Origin::Review { pull } => {
            let pull = engine.pull(pull).map(|pull| format!(" of {}#{}", pull.slug, pull.number)).unwrap_or_default();
            ("app", format!("The user started a review{pull}."))
        }
        _ => ("user", asked),
    };
    [(from, asked), ("you", said)].into_iter().filter(|(_, text)| !text.trim().is_empty()).collect()
}

fn tagged(tag: &str, text: &str) -> String {
    format!("<{tag}>\n{}\n</{tag}>", prompts::safe(text.trim(), &["user", "you", "summary", "app"]))
}

/// The start and the end of a text that is longer than `limit`, with what is missing between them.
fn ends(text: &str, limit: usize) -> String {
    if text.len() <= limit {
        return text.into();
    }
    let (mut from, mut to) = (limit / 2, text.len() - limit / 2);
    while !text.is_char_boundary(from) {
        from -= 1;
    }
    while !text.is_char_boundary(to) {
        to += 1;
    }
    let mut out = text[..from].to_string();
    let _ = write!(out, "\n[The app leaves out {} characters here]\n{}", text[from..to].chars().count(), &text[to..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    fn sent(text: &str, state: TurnState, reply: Option<&str>) -> Turn {
        let turn = fixtures::turn("t", &fixtures::thread("a"), 1);
        Turn { text: text.into(), state, reply: reply.map(String::from), origin: Origin::You, ..turn }
    }

    #[test]
    fn a_message_that_claude_did_not_read_leaves_the_notes_to_the_next_one() {
        let has_notes = |turn: Turn| takes_notes(&turn) && was_read(&turn);
        assert!(has_notes(sent("Go", TurnState::Done, None)));
        assert!(has_notes(sent("Go", TurnState::Stopped, Some("m1"))));
        assert!(has_notes(sent("/code-review now", TurnState::Done, Some("m1"))));
        assert!(!has_notes(sent("/nothing now", TurnState::Done, None)), "Claude Code does not know this command");
        assert!(!has_notes(sent("Go", TurnState::Stopped, None)), "the user stopped it before an answer");
        for local in ["/compact keep the plan", "/stats", "/reset", "/new", "/model opus"] {
            assert!(!has_notes(sent(local, TurnState::Done, None)), "{local}");
        }
        assert!(cleared(&sent("/reset", TurnState::Done, None)) && !cleared(&sent("/reset", TurnState::Stopped, None)));
        let remote = Turn { origin: Origin::Remote, ..sent("Go", TurnState::Done, None) };
        assert!(!has_notes(remote));
        let picked = Attachment::Skill { name: "compact".into() };
        assert!(!has_notes(Turn { attachments: vec![picked], ..sent("", TurnState::Done, None) }));
    }

    #[test]
    fn a_text_that_is_too_long_keeps_its_two_ends_and_says_what_is_missing() {
        assert_eq!(ends("short", 100), "short");
        let text = format!("start{}end", "é".repeat(1_000));
        let kept = ends(&text, 100);
        assert!(kept.starts_with("starté") && kept.ends_with("éend"), "{kept}");
        let missing: usize = text.chars().count() - kept.chars().filter(|c| *c == 'é').count() - "startend".len();
        assert!(kept.contains(&format!("[The app leaves out {missing} characters here]")), "{kept}");
    }

    #[test]
    fn a_block_that_came_back_is_not_in_the_note() {
        let block = |path: &str, line, back| Origin::Restored {
            checkpoint: "cp_1".into(),
            files: 1,
            block: Some(RevertedBlock {
                repo: "repo_a".into(),
                path: path.into(),
                line,
                context: if line == 12 { "fn you()".into() } else { String::new() },
                back,
            }),
        };
        // The newest first, as the thread gives them.
        let recent =
            [block("a.rs", 40, true), block("b.rs", 3, false), block("a.rs", 12, false), block("a.rs", 40, false)];
        assert_eq!(taken_blocks(&recent), "`a.rs:12` (fn you()), `b.rs:3`");
        assert_eq!(taken_blocks(&[block("a.rs", 40, true), block("a.rs", 40, false)]), "");
    }
}
