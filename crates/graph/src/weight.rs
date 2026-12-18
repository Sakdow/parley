use crate::changes::{Change, Read};
use crate::links::Graph;
use protocol::{Change3, Module};

/// The size of a module and of its change.
#[derive(Debug, Clone, Default)]
pub struct Weight {
    files: u32,
    lines_before: u32,
    lines_after: u32,
    added: u32,
    removed: u32,
    was_there: bool,
    is_there: bool,
    changed: bool,
}

impl Weight {
    pub fn add(&mut self, other: &Self) {
        self.files += other.files;
        self.lines_before += other.lines_before;
        self.lines_after += other.lines_after;
        self.added += other.added;
        self.removed += other.removed;
        self.was_there |= other.was_there;
        self.is_there |= other.is_there;
        self.changed |= other.changed;
    }

    pub fn unchanged(lines: u32) -> Self {
        Self { files: 1, lines_before: lines, lines_after: lines, was_there: true, is_there: true, ..Self::default() }
    }

    pub fn of_change(change: &Change, is_part: impl Fn(&Read) -> bool) -> Self {
        let before = change.before.as_ref().filter(|read| is_part(read));
        let after = change.after.as_ref().filter(|read| is_part(read));
        Self {
            files: 1,
            lines_before: before.map_or(0, Read::lines),
            lines_after: after.map_or(0, Read::lines),
            added: change.diff.added,
            removed: change.diff.removed,
            was_there: before.is_some(),
            is_there: after.is_some(),
            changed: true,
        }
    }

    pub fn change(&self) -> Change3 {
        match (self.was_there, self.is_there) {
            (false, true) => Change3::Added,
            (true, false) => Change3::Removed,
            _ if self.changed => Change3::Changed,
            _ => Change3::Same,
        }
    }

    pub fn describe(&self, id: &str, label: String) -> Module {
        Module {
            id: id.into(),
            label,
            files: self.files,
            lines_before: self.lines_before,
            lines_after: self.lines_after,
            added: self.added,
            removed: self.removed,
            change: self.change(),
        }
    }
}

/// A file has one module. A Go file that moves to another package has two.
pub fn weights_of_change(change: &Change, graph: &Graph) -> Vec<(String, Weight)> {
    let before = change.before.as_ref().and_then(Read::module).map(|module| graph.name(module.into()));
    let after = change.after.as_ref().and_then(Read::module).map(str::to_string);
    let weight = Weight::of_change(change, |read| read.lang.is_some());
    match (before, after) {
        (Some(old), Some(new)) if old != new => vec![
            (old, Weight { lines_after: 0, added: 0, is_there: false, ..weight.clone() }),
            (new, Weight { lines_before: 0, removed: 0, was_there: false, ..weight }),
        ],
        (_, Some(module)) | (Some(module), None) => vec![(module, weight)],
        (None, None) => Vec::new(),
    }
}
