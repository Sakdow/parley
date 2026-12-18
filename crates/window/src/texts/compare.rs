//! The difference between two texts, as the diff view takes it.

use protocol::{DiffLine, FileDiff, FileStatus, Hunk};
use std::ops::Range;

/// The lines without a change around each change.
const AROUND: usize = 3;
/// A longer comparison shows the whole middle as new, so it never takes more than some milliseconds.
const MOST: usize = 4_000_000;

pub fn compare(name: &str, old: &str, new: &str) -> FileDiff {
    let lines = changes(&old.lines().collect::<Vec<_>>(), &new.lines().collect::<Vec<_>>());
    FileDiff {
        path: name.into(),
        old_path: None,
        status: FileStatus::Modified,
        added: lines.iter().filter(|line| line.old.is_none()).count() as u32,
        removed: lines.iter().filter(|line| line.new.is_none()).count() as u32,
        hunks: hunks(&lines),
        binary: false,
        cut: false,
    }
}

/// All the lines of the two texts, in order. The removed lines come before the added ones.
fn changes(old: &[&str], new: &[&str]) -> Vec<DiffLine> {
    let start = old.iter().zip(new).take_while(|(old, new)| old == new).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(old, new)| old == new).count();
    let (a, b) = (&old[start..old.len() - end], &new[start..new.len() - end]);
    let common = if a.len() * b.len() > MOST { Vec::new() } else { common(a, b) };

    let mut lines = Vec::with_capacity(old.len() + b.len());
    let (mut at_old, mut at_new) = (0, 0);
    let mut put = |text: &str, has_old: bool, has_new: bool| {
        at_old += u32::from(has_old);
        at_new += u32::from(has_new);
        lines.push(DiffLine { old: has_old.then_some(at_old), new: has_new.then_some(at_new), text: text.into() });
    };
    old[..start].iter().for_each(|line| put(line, true, true));
    let (mut i, mut j) = (0, 0);
    for (x, y) in common.into_iter().chain([(a.len(), b.len())]) {
        a[i..x].iter().for_each(|line| put(line, true, false));
        b[j..y].iter().for_each(|line| put(line, false, true));
        if let Some(line) = a.get(x) {
            put(line, true, true);
        }
        (i, j) = (x + 1, y + 1);
    }
    old[old.len() - end..].iter().for_each(|line| put(line, true, true));
    lines
}

/// The places of the longest list of lines that the two texts have in the same order.
fn common(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let width = b.len() + 1;
    let mut best = vec![0_u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i * width + j] = if a[i] == b[j] {
                best[(i + 1) * width + j + 1] + 1
            } else {
                best[(i + 1) * width + j].max(best[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut found = Vec::new();
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            found.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if best[(i + 1) * width + j] >= best[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    found
}

fn hunks(lines: &[DiffLine]) -> Vec<Hunk> {
    let is_change = |line: &DiffLine| line.old.is_none() || line.new.is_none();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for at in (0..lines.len()).filter(|at| is_change(&lines[*at])) {
        let (from, to) = (at.saturating_sub(AROUND), (at + AROUND + 1).min(lines.len()));
        match ranges.last_mut() {
            Some(last) if from <= last.end => last.end = to,
            _ => ranges.push(from..to),
        }
    }
    let hunk = |range: Range<usize>| {
        let lines = lines[range].to_vec();
        let old_start = lines.iter().find_map(|line| line.old).unwrap_or(1);
        let new_start = lines.iter().find_map(|line| line.new).unwrap_or(1);
        Hunk { old_start, new_start, context: String::new(), lines }
    };
    ranges.into_iter().map(hunk).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn drawn(old: &str, new: &str) -> Vec<String> {
        let mark = |line: &DiffLine| match (line.old, line.new) {
            (Some(_), None) => '-',
            (None, Some(_)) => '+',
            _ => ' ',
        };
        let diff = compare("a.md", old, new);
        diff.hunks.iter().flat_map(|hunk| &hunk.lines).map(|line| format!("{}{}", mark(line), line.text)).collect()
    }

    #[test]
    fn the_lines_that_stay_are_found() {
        assert_eq!(drawn("a\nb\nc\nd", "a\nx\nc\ny\nd"), [" a", "-b", "+x", " c", "+y", " d"]);
        assert_eq!(drawn("a\nb", "a\nb"), Vec::<String>::new());
        assert_eq!(drawn("", "a"), ["+a"]);
        assert_eq!(drawn("a", ""), ["-a"]);
    }

    #[test]
    fn two_far_changes_make_two_hunks() {
        let old: Vec<String> = (1..=30).map(|line| format!("line {line}")).collect();
        let mut new = old.clone();
        new[4] = "five".into();
        new.remove(24);
        let diff = compare("a.md", &old.join("\n"), &new.join("\n"));
        assert_eq!((diff.added, diff.removed), (1, 2));
        assert_eq!(diff.hunks.len(), 2);
        assert_eq!((diff.hunks[0].old_start, diff.hunks[0].lines.len()), (2, 8));
        assert_eq!((diff.hunks[1].old_start, diff.hunks[1].new_start), (22, 22));
    }

    #[test]
    fn each_line_has_its_numbers() {
        let diff = compare("a.md", "a\nb\nc", "a\nc\nd");
        let numbers: Vec<_> = diff.hunks[0].lines.iter().map(|line| (line.old, line.new)).collect();
        assert_eq!(numbers, [(Some(1), Some(1)), (Some(2), None), (Some(3), Some(2)), (None, Some(3))]);
    }
}
