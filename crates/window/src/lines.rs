//! The lines of a virtual list: what changes between two versions, and where the page stays.

use gpui_kit::{ListOffset, ListState, px};
use std::ops::Range;

/// The lines after the top of the page that can hold its place.
const LOOKS: usize = 32;

/// What a list replaces. The other lines keep their height.
pub struct Moved {
    pub old: Range<usize>,
    pub new: Range<usize>,
    /// Where the page goes when the line at its top is one of the replaced ones.
    top: Option<ListOffset>,
}

impl Moved {
    /// `None` if the lines are the same.
    pub fn between<L: PartialEq>(list: &ListState, old: &[L], new: &[L]) -> Option<Self> {
        let (gone, came) = changed(old, new);
        if gone.is_empty() && came.is_empty() {
            return None;
        }
        let top = list.logical_scroll_top();
        let is_start = top.item_ix == 0 && top.offset_in_item == px(0.);
        let is_replaced = is_start || gone.contains(&top.item_ix);
        let item_ix = place(old, new, top.item_ix);
        Some(Self { old: gone, new: came, top: is_replaced.then_some(ListOffset { item_ix, ..top }) })
    }

    /// Call it after the splice of the list.
    pub fn keep_place(self, list: &ListState) {
        if let Some(top) = self.top {
            list.scroll_to(top);
        }
    }
}

/// Puts new lines in a list. The lines that the user reads do not move. `false` if the lines are the same.
pub fn put<L: PartialEq>(list: &ListState, lines: &mut Vec<L>, new: Vec<L>) -> bool {
    let Some(moved) = Moved::between(list, lines, &new) else { return false };
    *lines = new;
    list.splice(moved.old.clone(), moved.new.len());
    moved.keep_place(list);
    true
}

/// The lines between the ones that are the same at the start and at the end.
fn changed<L: PartialEq>(old: &[L], new: &[L]) -> (Range<usize>, Range<usize>) {
    let same = |(old, new): &(&L, &L)| old == new;
    let start = old.iter().zip(new).take_while(same).count();
    let most = old.len().min(new.len()) - start;
    let end = old.iter().rev().zip(new.iter().rev()).take(most).take_while(same).count();
    (start..old.len() - end, start..new.len() - end)
}

/// Where the line at the top of the page is now. The first line after it that stays says it.
fn place<L: PartialEq>(old: &[L], new: &[L], top: usize) -> usize {
    if top == 0 {
        return 0;
    }
    let after = old.iter().skip(top).take(LOOKS).enumerate();
    let kept = after.filter_map(|(at, line)| Some((at, new.iter().position(|new| new == line)?))).next();
    kept.map_or(top, |(at, line)| line.saturating_sub(at)).min(new.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn only_the_lines_that_are_not_the_same_change() {
        let of = |old: &str, new: &str| changed(&lines(old), &lines(new));
        assert_eq!(of("abcd", "abcd"), (4..4, 4..4));
        assert_eq!(of("abcd", "aXbcd"), (1..1, 1..2));
        assert_eq!(of("abcd", "acd"), (1..2, 1..1));
        assert_eq!(of("aab", "aaab"), (2..2, 2..3), "the same line two times counts one time");
        assert_eq!(of("", "ab"), (0..0, 0..2));
    }

    #[test]
    fn the_page_stays_on_the_line_at_its_top() {
        let of = |old: &str, new: &str, top: usize| place(&lines(old), &lines(new), top);
        assert_eq!(of("habcd", "hXabcd", 2), 3, "a line came above");
        assert_eq!(of("habcd", "hbcd", 2), 1, "a line left above");
        assert_eq!(of("habcd", "haXcd", 2), 2, "the line itself changed");
        assert_eq!(of("habcd", "Xhabcd", 0), 0, "the start of the page stays the start");
        assert_eq!(of("habcd", "xy", 3), 2, "no line stays");
    }
}
