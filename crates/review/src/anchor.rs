//! Finds the line of a message again after the pull request changed.

use protocol::{Anchor, DiffSide, FileDiff};
use similar::{Algorithm, DiffOp, capture_diff_slices};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Follow {
    Same,
    Moved(Anchor),
    /// The line is not in the new diff.
    Lost,
}

/// How many lines around the anchor count as its neighbours, on each side.
const REACH: usize = 3;

/// Compares the two diffs of the pull request. The sequence of the lines finds the new place first. If the line itself
/// changed place, its text finds it. A text that is in the file more than one time, for example `}`, needs a neighbour
/// that also matches, so a message never moves to a line that only looks the same.
#[tracing::instrument(skip_all, fields(line = anchor.line))]
pub fn follow(anchor: &Anchor, old_diff: &[FileDiff], new_diff: &[FileDiff]) -> Follow {
    let old = old_diff.iter().find(|f| f.path == anchor.path).map(|f| side(f, anchor.side)).unwrap_or_default();
    let origin = old.iter().position(|l| l.number == anchor.line && same(l.text, &anchor.text) > 0);
    let before = origin.map(|at| (old.as_slice(), at));

    let mut best: Option<(u32, Anchor)> = None;
    for file in candidates(anchor, old_diff, new_diff) {
        let new = side(file, anchor.side);
        let Some((at, score)) = locate(anchor, before, &new) else { continue };
        if best.as_ref().is_none_or(|(top, _)| score > *top) {
            let line = &new[at];
            let path = file.path.clone();
            best = Some((score, Anchor { path, side: anchor.side, line: line.number, text: line.text.into() }));
        }
    }
    match best {
        Some((_, found)) if found == *anchor => Follow::Same,
        Some((_, found)) => Follow::Moved(found),
        None => Follow::Lost,
    }
}

#[derive(Debug, Clone, Copy)]
struct Line<'a> {
    number: u32,
    text: &'a str,
}

fn side(file: &FileDiff, side: DiffSide) -> Vec<Line<'_>> {
    let lines = file.hunks.iter().flat_map(|h| &h.lines);
    lines
        .filter_map(|l| {
            let number = if side == DiffSide::Old { l.old } else { l.new }?;
            Some(Line { number, text: &l.text })
        })
        .collect()
}

/// The file with the same path. If it is gone, the files that can be its new name.
fn candidates<'a>(anchor: &Anchor, old_diff: &[FileDiff], new_diff: &'a [FileDiff]) -> Vec<&'a FileDiff> {
    if let Some(file) = new_diff.iter().find(|f| f.path == anchor.path) {
        return vec![file];
    }
    let before = old_diff.iter().find(|f| f.path == anchor.path).and_then(|f| f.old_path.as_deref());
    let renamed = |f: &&FileDiff| {
        let from = f.old_path.as_deref();
        from.is_some() && (from == Some(&anchor.path) || from == before)
    };
    if let Some(file) = new_diff.iter().find(renamed) {
        return vec![file];
    }
    new_diff.iter().filter(|f| !old_diff.iter().any(|o| o.path == f.path)).collect()
}

/// The index of the line in `new` and how sure the choice is.
fn locate(anchor: &Anchor, before: Option<(&[Line], usize)>, new: &[Line]) -> Option<(usize, u32)> {
    let copies = new.iter().filter(|l| same(l.text, &anchor.text) > 0).count();
    if copies == 0 {
        return None;
    }
    let trusted = |score: u32| score > 0 || (copies == 1 && is_telling(&anchor.text));
    let Some((old, at)) = before else {
        let exact = new.iter().position(|l| l.number == anchor.line && same(l.text, &anchor.text) > 0);
        let only = || new.iter().position(|l| same(l.text, &anchor.text) > 0).filter(|_| trusted(0));
        return exact.or_else(only).map(|i| (i, 0));
    };
    if let Some(to) = aligned(old, at, new) {
        let score = around(old, at, new, to);
        if trusted(score) {
            return Some((to, score + 1));
        }
    }
    let distance = |i: usize| new[i].number.abs_diff(anchor.line);
    (0..new.len())
        .filter(|i| same(new[*i].text, &anchor.text) > 0)
        .map(|i| (i, around(old, at, new, i)))
        .filter(|(_, score)| trusted(*score))
        .max_by_key(|(i, score)| (*score, same(new[*i].text, &anchor.text), std::cmp::Reverse(distance(*i))))
}

/// Where a line diff of the two versions puts the line.
fn aligned(old: &[Line], at: usize, new: &[Line]) -> Option<usize> {
    let texts = |lines: &[Line]| lines.iter().map(|l| l.text.trim().to_string()).collect::<Vec<_>>();
    capture_diff_slices(Algorithm::Patience, &texts(old), &texts(new)).into_iter().find_map(|op| match op {
        DiffOp::Equal { old_index, new_index, len } if (old_index..old_index + len).contains(&at) => {
            Some(new_index + at - old_index)
        }
        _ => None,
    })
}

/// The weight of the neighbours that are the same. A neighbour without a word does not count.
fn around(old: &[Line], at: usize, new: &[Line], to: usize) -> u32 {
    let mut score = 0;
    for step in 1..=REACH {
        let weight = (REACH + 1 - step) as u32;
        let above = at.checked_sub(step).zip(to.checked_sub(step));
        for (i, j) in [above, Some((at + step, to + step))].into_iter().flatten() {
            let pair = old.get(i).zip(new.get(j));
            if pair.is_some_and(|(a, b)| is_telling(a.text) && same(a.text, b.text) > 0) {
                score += weight;
            }
        }
    }
    score
}

/// 2 for the same text, 1 if only the spaces at both ends differ.
fn same(a: &str, b: &str) -> u8 {
    if a == b { 2 } else { u8::from(a.trim() == b.trim() && !a.trim().is_empty()) }
}

fn is_telling(text: &str) -> bool {
    text.chars().filter(|c| c.is_alphanumeric()).count() >= 3
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_diff;

    /// A diff that adds a whole file.
    fn added(path: &str, lines: &[&str]) -> Vec<FileDiff> {
        let body: String = lines.iter().map(|l| format!("+{l}\n")).collect();
        parse_diff(&format!(
            "diff --git a/{path} b/{path}\nnew file mode 100644\n--- /dev/null\n+++ b/{path}\n@@ -0,0 +1,{} @@\n{body}",
            lines.len()
        ))
    }

    fn anchor(line: u32, text: &str) -> Anchor {
        Anchor { path: "a.ts".into(), side: DiffSide::New, line, text: text.into() }
    }

    const FILE: [&str; 8] =
        ["function one() {", "  return 1;", "}", "", "function two() {", "  log();", "  return 2;", "}"];

    fn moved(line: u32, text: &str) -> Follow {
        Follow::Moved(anchor(line, text))
    }

    #[test]
    fn a_line_that_did_not_move_is_the_same() {
        let diff = added("a.ts", &FILE);
        for (index, text) in FILE.iter().enumerate() {
            assert_eq!(follow(&anchor(index as u32 + 1, text), &diff, &diff), Follow::Same, "line {}", index + 1);
        }
    }

    #[test]
    fn a_line_goes_down_when_lines_arrive_above() {
        let new: Vec<&str> = ["import a;", "import b;", ""].into_iter().chain(FILE).collect();
        let (old, new) = (added("a.ts", &FILE), added("a.ts", &new));
        assert_eq!(follow(&anchor(7, "  return 2;"), &old, &new), moved(10, "  return 2;"));
        assert_eq!(follow(&anchor(8, "}"), &old, &new), moved(11, "}"));
        assert_eq!(follow(&anchor(3, "}"), &old, &new), moved(6, "}"));
    }

    #[test]
    fn a_changed_or_deleted_line_is_lost() {
        let old = added("a.ts", &FILE);
        let mut changed = FILE;
        changed[5] = "  trace();";
        assert_eq!(follow(&anchor(6, "  log();"), &old, &added("a.ts", &changed)), Follow::Lost);
        assert_eq!(follow(&anchor(6, "  log();"), &old, &added("a.ts", &FILE[..4])), Follow::Lost);
        assert_eq!(follow(&anchor(6, "  log();"), &old, &[]), Follow::Lost);
    }

    #[test]
    fn a_common_line_does_not_jump_to_a_twin() {
        let old = added("a.ts", &FILE);
        let new = added("a.ts", &["function three() {", "  run();", "}"]);
        assert_eq!(follow(&anchor(8, "}"), &old, &new), Follow::Lost);
        let twins = ["  a();", "  return null;", "}", "  b();", "  return null;", "}"];
        let one = ["  a();", "  return null;", "}", "  c();", "  d();"];
        let (old, new) = (added("a.ts", &twins), added("a.ts", &one));
        assert_eq!(follow(&anchor(2, "  return null;"), &old, &new), Follow::Same);
    }

    #[test]
    fn a_new_indent_keeps_the_message() {
        let new = ["function two() {", "  if (on) {", "    log();", "  }", "  return 2;", "}"];
        let (old, new) = (added("a.ts", &FILE), added("a.ts", &new));
        assert_eq!(follow(&anchor(6, "  log();"), &old, &new), moved(3, "    log();"));
    }

    #[test]
    fn a_line_that_changes_place_in_the_file_is_found_by_its_text() {
        let new: Vec<&str> = FILE[4..].iter().chain(&[""]).chain(&FILE[..3]).copied().collect();
        let (old, new) = (added("a.ts", &FILE), added("a.ts", &new));
        assert_eq!(follow(&anchor(2, "  return 1;"), &old, &new), moved(7, "  return 1;"));
        assert_eq!(follow(&anchor(6, "  log();"), &old, &new), moved(2, "  log();"));
    }

    #[test]
    fn the_message_follows_a_renamed_file() {
        let old = added("a.ts", &FILE);
        let found = Follow::Moved(Anchor { path: "b.ts".into(), ..anchor(6, "  log();") });
        assert_eq!(follow(&anchor(6, "  log();"), &old, &added("b.ts", &FILE)), found);

        let mut renamed = added("b.ts", &FILE);
        renamed[0].old_path = Some("a.ts".into());
        let noise = added("c.ts", &FILE);
        assert_eq!(follow(&anchor(6, "  log();"), &old, &[noise, renamed].concat()), found);
    }

    #[test]
    fn each_side_has_its_own_lines() {
        let diff = |start: u32| {
            parse_diff(&format!(
                "diff --git a/a.ts b/a.ts\n--- a/a.ts\n+++ b/a.ts\n@@ -{start},3 +{start},2 @@\n keep();\n-remove();\n end();\n"
            ))
        };
        let gone = Anchor { side: DiffSide::Old, ..anchor(11, "remove();") };
        assert_eq!(follow(&gone, &diff(10), &diff(30)), Follow::Moved(Anchor { line: 31, ..gone.clone() }));
        assert_eq!(follow(&anchor(11, "remove();"), &diff(10), &diff(30)), Follow::Lost);
    }

    #[test]
    fn without_the_old_diff_only_the_text_decides() {
        let new = added("a.ts", &FILE);
        assert_eq!(follow(&anchor(6, "  log();"), &[], &new), Follow::Same);
        assert_eq!(follow(&anchor(2, "  log();"), &[], &new), moved(6, "  log();"));
        assert_eq!(follow(&anchor(99, "}"), &[], &new), Follow::Lost);
    }

    #[test]
    fn a_blank_line_follows_its_neighbours() {
        let new: Vec<&str> = ["import a;"].into_iter().chain(FILE).collect();
        assert_eq!(follow(&anchor(4, ""), &added("a.ts", &FILE), &added("a.ts", &new)), moved(5, ""));
    }
}
