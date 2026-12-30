//! The names and the marks of the kinds of a comment and of the verdicts of a review.

use protocol::{Anchor, MessageKind, ReviewMessage, Verdict};
use ui::prelude::*;

pub const KINDS: [MessageKind; 5] =
    [MessageKind::Blocking, MessageKind::Issue, MessageKind::Question, MessageKind::Suggestion, MessageKind::Nitpick];

pub const VERDICTS: [Verdict; 3] = [Verdict::Approve, Verdict::Comment, Verdict::RequestChanges];

pub fn kind_name(kind: MessageKind) -> &'static str {
    match kind {
        MessageKind::Blocking => "Blocks the merge",
        MessageKind::Issue => "Problem",
        MessageKind::Question => "Question",
        MessageKind::Suggestion => "Idea",
        MessageKind::Nitpick => "Detail",
    }
}

pub fn kind_mark(kind: MessageKind, cx: &App) -> (Icon, Hsla) {
    let c = cx.colors();
    match kind {
        MessageKind::Blocking => (Icon::Halt, c.removed),
        MessageKind::Issue => (Icon::Alert, c.hues.amber),
        MessageKind::Question => (Icon::Ask, c.hues.blue),
        MessageKind::Suggestion => (Icon::Bulb, c.hues.sage),
        MessageKind::Nitpick => (Icon::Speck, c.text_faint),
    }
}

/// The menu of the kinds, for a comment and for one that the user writes.
pub fn kinds(
    id: SharedString,
    current: MessageKind,
    focus: &FocusHandle,
    pick: impl Fn(MessageKind, &mut Window, &mut App) + Clone + 'static,
    cx: &App,
) -> Menu {
    KINDS.into_iter().fold(Menu::new(id).width(210.).keyboard(focus), |menu, kind| {
        let pick = pick.clone();
        let (glyph, hue) = kind_mark(kind, cx);
        menu.item(kind_name(kind), move |_, window, cx| pick(kind, window, cx))
            .lead(icon(glyph).text_color(hue))
            .checked(kind == current)
    })
}

pub fn verdict_name(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "Comment",
        Verdict::Approve => "Approve",
        Verdict::RequestChanges => "Request changes",
    }
}

pub fn verdict_mark(verdict: Verdict, cx: &App) -> (Icon, Hsla) {
    let c = cx.colors();
    match verdict {
        Verdict::Comment => (Icon::Message, c.text_soft),
        Verdict::Approve => (Icon::Check, c.added),
        Verdict::RequestChanges => (Icon::Halt, c.removed),
    }
}

/// `Claude proposes to approve`
pub fn proposes(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "Claude proposes to comment",
        Verdict::Approve => "Claude proposes to approve",
        Verdict::RequestChanges => "Claude proposes to ask for changes",
    }
}

/// `split.py:42`
pub fn place(anchor: &Anchor) -> String {
    format!("{}:{}", crate::words::file_name(&anchor.path), anchor.line)
}

/// The words of a comment under its title. The title of a comment of the user is the start of its text.
pub fn under(message: &ReviewMessage) -> String {
    let text = message.text.trim();
    let is_said = message.original.is_none() && text.trim_end_matches('.') == message.title;
    if is_said { String::new() } else { text.to_string() }
}
