#![allow(dead_code, reason = "each test file uses a part of it")]

use graph::{MapInput, Memory, Options, Other, Source};
use protocol::{ArchMap, Change3, DiffLine, FileDiff, FileStatus, Hunk, PointKind};
use std::collections::{BTreeSet, HashSet};

/// The differences between two repositories. A change of a file is one hunk that replaces all its lines.
pub fn diff(before: &Memory, after: &Memory) -> Vec<FileDiff> {
    let paths: BTreeSet<String> = before.files().into_iter().chain(after.files()).collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let (old, new) = (before.read(&path), after.read(&path));
            let status = match (&old, &new) {
                (None, Some(_)) => FileStatus::Added,
                (Some(_), None) => FileStatus::Deleted,
                (Some(old), Some(new)) if old != new => FileStatus::Modified,
                _ => return None,
            };
            Some(file_diff(path, None, status, old.as_deref().unwrap_or(""), new.as_deref().unwrap_or("")))
        })
        .collect()
}

pub fn file_diff(path: String, old_path: Option<String>, status: FileStatus, old: &str, new: &str) -> FileDiff {
    let kept_old: HashSet<&str> = old.lines().collect();
    let kept_new: HashSet<&str> = new.lines().collect();
    let mut lines = Vec::new();
    for (at, line) in old.lines().enumerate().filter(|(_, line)| !kept_new.contains(line)) {
        lines.push(DiffLine { old: Some(at as u32 + 1), new: None, text: line.into() });
    }
    let removed = lines.len() as u32;
    for (at, line) in new.lines().enumerate().filter(|(_, line)| !kept_old.contains(line)) {
        lines.push(DiffLine { old: None, new: Some(at as u32 + 1), text: line.into() });
    }
    let added = lines.len() as u32 - removed;
    let hunks = vec![Hunk { old_start: 1, new_start: 1, context: String::new(), lines }];
    FileDiff { path, old_path, status, added, removed, hunks, binary: false, cut: false }
}

pub fn compare(before: &Memory, after: &Memory) -> ArchMap {
    compare_with(before, after, &[], &Options::default())
}

pub fn compare_with(before: &Memory, after: &Memory, others: &[(&str, &Memory)], options: &Options) -> ArchMap {
    let files = diff(before, after);
    let others: Vec<Other> = others.iter().map(|(name, source)| Other { name, source: *source }).collect();
    graph::map(MapInput { before, after, files: &files, others: &others }, options)
}

/// The links of a map with this change, as `from > to`.
pub fn links(map: &ArchMap, change: Change3) -> Vec<String> {
    let links = map.links.iter().filter(|link| link.change == change);
    links.map(|link| format!("{} > {}", link.from, link.to)).collect()
}

/// The new links of the points that go against the usual direction.
pub fn against(map: &ArchMap) -> Vec<String> {
    map.points
        .iter()
        .filter_map(|point| match &point.kind {
            PointKind::NewLink { from, to, against: true } => Some(format!("{from} > {to}")),
            _ => None,
        })
        .collect()
}

pub fn subjects(map: &ArchMap, wanted: impl Fn(&PointKind) -> bool) -> Vec<&str> {
    map.points.iter().filter(|point| wanted(&point.kind)).map(|point| point.subject.as_str()).collect()
}
