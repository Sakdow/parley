//! The text of a remark on the forge, with the labels of Conventional Comments.

use protocol::{MessageKind, ReviewMessage, ReviewSettings};

pub fn label(kind: MessageKind) -> &'static str {
    match kind {
        MessageKind::Blocking => "issue (blocking)",
        MessageKind::Issue => "issue (non-blocking)",
        MessageKind::Question => "question",
        MessageKind::Suggestion => "suggestion",
        MessageKind::Nitpick => "nitpick",
    }
}

/// Writes the label, the title and the text.
pub fn format(message: &ReviewMessage, settings: &ReviewSettings) -> String {
    let body = body(message);
    if settings.conventional && !body.is_empty() { format!("{}: {body}", label(message.kind)) } else { body }
}

/// The title and the text. A label that is already in the message is removed, so a text that Claude or the user starts
/// with `question:` does not get a second one. The title of a comment of the user is the start of its text.
pub(crate) fn body(message: &ReviewMessage) -> String {
    match (clean(&message.title), clean(&message.text)) {
        ("", text) => text.to_string(),
        (title, "") => title.to_string(),
        (title, text) if text.starts_with(title) => text.to_string(),
        (title, text) => format!("{title}\n\n{text}"),
    }
}

fn clean(text: &str) -> &str {
    let text = text.trim();
    split_label(text).map_or(text, |(_, rest)| rest)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub kind: MessageKind,
    /// The first paragraph if another one follows and if it is one line. Empty otherwise.
    pub title: String,
    pub text: String,
}

/// Reads a remark of the forge. `None` if it has no label that the app knows.
pub fn parse(body: &str) -> Option<Parsed> {
    let body = body.replace("\r\n", "\n");
    let (kind, rest) = split_label(body.trim())?;
    let (title, text) = match rest.split_once("\n\n") {
        Some((title, text)) if !title.contains('\n') => (title.trim(), text.trim()),
        _ => ("", rest),
    };
    Some(Parsed { kind, title: title.into(), text: text.into() })
}

/// Finds `label:` or `label (decoration):` at the start, also in bold. The words come from the Conventional Comments
/// site. Only an issue blocks, and only if it says so.
fn split_label(text: &str) -> Option<(MessageKind, &str)> {
    let (head, rest) = text.split_once(':')?;
    let (head, rest) = match head.strip_prefix("**") {
        Some(bold) => match bold.strip_suffix("**") {
            Some(head) => (head, rest),
            None => (bold, rest.strip_prefix("**")?),
        },
        None => (head, rest),
    };
    let (word, decoration) = match head.split_once('(') {
        Some((word, decoration)) => (word, decoration.strip_suffix(')')?),
        None => (head, ""),
    };
    let blocking = decoration.split(',').any(|d| d.trim().eq_ignore_ascii_case("blocking"));
    let kind = match word.trim().to_ascii_lowercase().as_str() {
        "issue" if blocking => MessageKind::Blocking,
        "issue" => MessageKind::Issue,
        "question" => MessageKind::Question,
        "suggestion" => MessageKind::Suggestion,
        "nitpick" | "nit" => MessageKind::Nitpick,
        _ => return None,
    };
    Some((kind, rest.trim_start()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use protocol::{Anchor, DiffSide, MessageState, Timestamp};

    pub fn message(id: &str, kind: MessageKind, title: &str, text: &str) -> ReviewMessage {
        ReviewMessage {
            kept: false,
            id: id.into(),
            pull: "pr_1".into(),
            anchor: Anchor { path: "src/a.ts".into(), side: DiffSide::New, line: 4, text: "const a = 1;".into() },
            kind,
            title: title.into(),
            text: text.into(),
            original: None,
            wrote: None,
            on: None,
            proof: None,
            state: MessageState::Draft,
            at: Timestamp(0),
        }
    }

    const KINDS: [MessageKind; 5] = [
        MessageKind::Blocking,
        MessageKind::Issue,
        MessageKind::Question,
        MessageKind::Suggestion,
        MessageKind::Nitpick,
    ];

    fn plain() -> ReviewSettings {
        ReviewSettings { conventional: false, ..ReviewSettings::default() }
    }

    #[test]
    fn each_kind_has_its_label() {
        let first = |kind| format(&message("m", kind, "", "Look"), &ReviewSettings::default());
        assert_eq!(
            KINDS.map(first),
            [
                "issue (blocking): Look",
                "issue (non-blocking): Look",
                "question: Look",
                "suggestion: Look",
                "nitpick: Look"
            ]
        );
    }

    #[test]
    fn what_is_written_is_read_back() {
        for kind in KINDS {
            for (title, text) in
                [("", "One line"), ("A title", "A text\nwith 2 lines\n\nand a paragraph"), ("", "a: b")]
            {
                let written = format(&message("m", kind, title, text), &ReviewSettings::default());
                assert_eq!(parse(&written), Some(Parsed { kind, title: title.into(), text: text.into() }));
            }
        }
    }

    #[test]
    fn the_title_and_the_text_do_not_repeat() {
        let settings = ReviewSettings::default();
        let twice = message("m", MessageKind::Issue, "The key is gone", "The key is gone. The node reads it.");
        assert_eq!(format(&twice, &settings), "issue (non-blocking): The key is gone. The node reads it.");
        assert_eq!(
            format(&message("m", MessageKind::Issue, "Only a title", " "), &settings),
            "issue (non-blocking): Only a title"
        );
        assert_eq!(format(&message("m", MessageKind::Issue, "", " "), &settings), "");
    }

    #[test]
    fn the_kind_of_the_message_wins_over_a_label_in_its_text() {
        let labelled = message("m", MessageKind::Nitpick, "", "issue (blocking): rename this");
        assert_eq!(format(&labelled, &ReviewSettings::default()), "nitpick: rename this");
        assert_eq!(format(&labelled, &plain()), "rename this");
    }

    #[test]
    fn the_labels_are_a_setting() {
        assert_eq!(
            format(&message("m", MessageKind::Question, "Why?", "I see no reason."), &plain()),
            "Why?\n\nI see no reason."
        );
    }

    #[test]
    fn other_ways_to_write_a_label_are_read() {
        let kind = |text: &str| parse(text).map(|p| p.kind);
        assert_eq!(kind("**issue (blocking):** x"), Some(MessageKind::Blocking));
        assert_eq!(kind("**issue**: x"), Some(MessageKind::Issue));
        assert_eq!(kind("Issue (security, blocking): x"), Some(MessageKind::Blocking));
        assert_eq!(kind("suggestion (blocking): x"), Some(MessageKind::Suggestion));
        assert_eq!(kind("nit: x"), Some(MessageKind::Nitpick));
        for text in ["", "praise: nice", "see https://forge.test", "issue (blocking: x", "a question", "the issue: x"] {
            assert_eq!(kind(text), None, "{text}");
        }
    }
}
