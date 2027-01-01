//! The threads that go to the archive and come back: each row moves one time, when the state of its thread changes.

use super::{Sidebar, side};
use crate::client::Ask as _;
use protocol::{RowOf, ThreadId};
use std::collections::{HashMap, HashSet};
use ui::prelude::*;

/// A row that moves now.
pub(super) struct Leaf {
    thread: ThreadId,
    pub way: SideWay,
    /// The name of its group and its place in it.
    group: &'static str,
    at: usize,
    /// The list already went to it.
    seen: bool,
    turn: usize,
}

#[derive(Default)]
pub(super) struct Leaves {
    archived: HashSet<ThreadId>,
    /// Where each row was in the last picture.
    shown: HashMap<ThreadId, (&'static str, usize)>,
    moving: Vec<Leaf>,
    turn: usize,
}

impl Leaves {
    /// The rows of a group for the next picture.
    pub fn place(&mut self, group: &'static str, rows: &[RowOf]) {
        self.shown.retain(|_, (known, _)| *known != group);
        self.shown.extend(rows.iter().enumerate().filter_map(|(at, row)| match row {
            RowOf::Thread(thread) => Some((thread.clone(), (group, at))),
            _ => None,
        }));
    }

    /// The rows that leave this group, from the first one.
    pub fn leaving(&self, group: &'static str) -> Vec<(usize, RowOf)> {
        let leaves = self.moving.iter().filter(|leaf| leaf.way == SideWay::Leaves && leaf.group == group);
        let mut leaves: Vec<_> = leaves.map(|leaf| (leaf.at, RowOf::Thread(leaf.thread.clone()))).collect();
        leaves.sort_by_key(|(at, _)| *at);
        leaves
    }

    /// How a group moves when it has no row that stays: it leaves with its last one and comes back with its first one.
    pub fn alone(&self, rows: &[RowOf]) -> Option<SideWay> {
        let comes = |row: &RowOf| {
            let mut leaves = self.moving.iter().filter(|leaf| leaf.way == SideWay::Arrives);
            leaves.any(|leaf| *row == RowOf::Thread(leaf.thread.clone()))
        };
        match rows {
            [] => Some(SideWay::Leaves),
            [row] if comes(row) => Some(SideWay::Arrives),
            _ => None,
        }
    }

    /// The row comes back. The second value is true for its first picture.
    pub fn arrives(&mut self, row: &RowOf) -> (bool, bool) {
        let is_it = |leaf: &&mut Leaf| leaf.way == SideWay::Arrives && *row == RowOf::Thread(leaf.thread.clone());
        let Some(leaf) = self.moving.iter_mut().find(is_it) else { return (false, false) };
        (true, !std::mem::replace(&mut leaf.seen, true))
    }
}

impl Sidebar {
    /// Finds the threads that went to the archive or left it since the last look. The first state moves nothing.
    pub(super) fn follow_archive(&mut self, is_first: bool, cx: &mut Context<Self>) {
        let threads = cx.replica().threads.values();
        let archived: HashSet<_> = threads.filter(|thread| thread.archived).map(|thread| thread.id.clone()).collect();
        let before = std::mem::replace(&mut self.leaves.archived, archived.clone());
        if is_first || motion::is_still(cx) {
            self.leaves.moving.clear();
            return;
        }
        for thread in archived.difference(&before) {
            self.leaves.moving.retain(|leaf| leaf.thread != *thread);
            if let Some((group, at)) = self.leaves.shown.remove(thread) {
                self.moves(thread.clone(), SideWay::Leaves, group, at, cx);
            }
        }
        for thread in before.difference(&archived) {
            self.leaves.moving.retain(|leaf| leaf.thread != *thread);
            self.moves(thread.clone(), SideWay::Arrives, "", 0, cx);
        }
    }

    fn moves(&mut self, thread: ThreadId, way: SideWay, group: &'static str, at: usize, cx: &mut Context<Self>) {
        self.leaves.turn += 1;
        let turn = self.leaves.turn;
        self.leaves.moving.push(Leaf { thread, way, group, at, seen: false, turn });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(way.lasts()).await;
            this.update(cx, |this, cx| {
                this.leaves.moving.retain(|leaf| leaf.turn != turn);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A row that is not in the list any more, while it leaves. Nothing answers in it.
    pub(super) fn leaving_row(&self, of: &RowOf, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let said = side::say(of, cx)?;
        let row = SideRow::new(format!("leaving-{}", side::id_of(of)), said.title).mark(said.mark);
        let row = row.when_some(said.detail, SideRow::detail).when_some(said.age, SideRow::age);
        Some(side_moves(row, SideWay::Leaves, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_that_leaves_keeps_its_place_in_its_group() {
        let row = |id: &str| RowOf::Thread(id.into());
        let mut leaves = Leaves::default();
        leaves.place("Recent", &[row("a"), row("b"), row("c")]);
        leaves.place("Working", &[row("d")]);
        assert_eq!(leaves.shown[&"c".into()], ("Recent", 2));
        for (turn, thread) in ["c", "a"].into_iter().enumerate() {
            let (group, at) = leaves.shown.remove(&thread.into()).expect("the row was there");
            let leaf = Leaf { thread: thread.into(), way: SideWay::Leaves, group, at, seen: false, turn };
            leaves.moving.push(leaf);
        }
        assert_eq!(leaves.leaving("Recent"), [(0, row("a")), (2, row("c"))]);
        assert!(leaves.leaving("Working").is_empty());
        leaves.place("Recent", &[row("b")]);
        assert_eq!(leaves.shown.len(), 2, "the other groups keep their rows");
    }

    #[test]
    fn a_group_moves_with_its_only_row() {
        let row = |id: &str| RowOf::Thread(id.into());
        let mut leaves = Leaves::default();
        let leaf = Leaf { thread: "a".into(), way: SideWay::Arrives, group: "", at: 0, seen: true, turn: 1 };
        leaves.moving.push(leaf);
        assert_eq!(leaves.alone(&[row("a")]), Some(SideWay::Arrives));
        assert_eq!(leaves.alone(&[row("a"), row("b")]), None, "a row was there before");
        assert_eq!(leaves.alone(&[row("b")]), None);
        assert_eq!(leaves.alone(&[]), Some(SideWay::Leaves), "only the rows that leave still show it");
    }
}
