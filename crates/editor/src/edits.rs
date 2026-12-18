//! Edits of one text: apply them, or find them between two versions.

use crate::position::Lines;
use anyhow::{Result, ensure};
use protocol::TextEdit;
use similar::{Algorithm, DiffOp, capture_diff_slices};

/// Applies the edits of one file. All the positions refer to `text` before the first edit.
pub fn apply(text: &str, edits: &[TextEdit]) -> Result<String> {
    let lines = Lines::new(text);
    let mut spans: Vec<_> =
        edits.iter().map(|edit| (lines.offset(edit.from), lines.offset(edit.to), &edit.text)).collect();
    spans.sort_by_key(|(from, to, _)| (*from, *to));
    let mut result = String::with_capacity(text.len());
    let mut done = 0;
    for (from, to, new) in spans {
        ensure!(from >= done && to >= from, "Two edits change the same text. Ask for the edits again.");
        result.push_str(&text[done..from]);
        result.push_str(new);
        done = to;
    }
    result.push_str(&text[done..]);
    Ok(result)
}

/// The edits that change `before` into `after`, by whole lines. They keep the cursor of the window in its place.
pub fn between(path: &str, before: &str, after: &str) -> Vec<TextEdit> {
    let old: Vec<_> = before.split_inclusive('\n').collect();
    let new: Vec<_> = after.split_inclusive('\n').collect();
    let lines = Lines::new(before);
    let mut starts = vec![0];
    starts.extend(old.iter().scan(0, |at, line| {
        *at += line.len();
        Some(*at)
    }));
    capture_diff_slices(Algorithm::Myers, &old, &new)
        .iter()
        .filter(|op| !matches!(op, DiffOp::Equal { .. }))
        .map(|op| TextEdit {
            path: path.to_owned(),
            from: lines.position(starts[op.old_range().start]),
            to: lines.position(starts[op.old_range().end]),
            text: new[op.new_range()].concat(),
        })
        .collect()
}

#[cfg(test)]
mod test {
    use super::*;

    fn edit(from: (u32, u32), to: (u32, u32), text: &str) -> TextEdit {
        TextEdit { path: "a".into(), from, to, text: text.into() }
    }

    #[test]
    fn applies_edits_in_any_order() {
        let edits = [edit((2, 1), (2, 4), "TWO"), edit((1, 1), (1, 1), "// "), edit((1, 4), (2, 1), "\n\n")];
        assert_eq!(apply("one\ntwo\n", &edits).unwrap(), "// one\n\nTWO\n");
    }

    #[test]
    fn columns_count_utf_16_units() {
        assert_eq!(apply("🦀é = 1", &[edit((1, 3), (1, 4), "e")]).unwrap(), "🦀e = 1");
    }

    #[test]
    fn two_inserts_at_one_place_keep_their_order() {
        let edits = [edit((1, 1), (1, 1), "a"), edit((1, 1), (1, 1), "b")];
        assert_eq!(apply("c", &edits).unwrap(), "abc");
    }

    #[test]
    fn refuses_edits_that_overlap() {
        assert!(apply("abcdef", &[edit((1, 1), (1, 4), ""), edit((1, 3), (1, 5), "")]).is_err());
    }

    #[test]
    fn an_end_after_the_text_replaces_all() {
        assert_eq!(apply("a\nb", &[edit((1, 1), (99, 1), "new\n")]).unwrap(), "new\n");
    }

    #[test]
    fn edits_between_two_texts_are_small_and_exact() {
        let before = "a\nb \nc\nd\ne";
        let after = "a\nb\nc\nd\ne\n";
        let edits = between("a", before, after);
        assert_eq!(edits, [edit((2, 1), (3, 1), "b\n"), edit((5, 1), (5, 2), "e\n")]);
        assert_eq!(apply(before, &edits).unwrap(), after);
    }

    #[test]
    fn edits_between_special_texts_round_trip() {
        for (before, after) in [("", "a\n"), ("a\n", ""), ("a\r\nb\r\n", "a\nb\n"), ("a", "a"), ("a\nb\n", "b\na\n")] {
            assert_eq!(apply(before, &between("a", before, after)).unwrap(), after);
        }
        assert!(between("a", "same\n", "same\n").is_empty());
    }
}
