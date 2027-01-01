//! The branch beside a conversation. It starts at the first change and ends where the pull request merges, whose light
//! goes down along it.

use super::{ThreadView, pieces::Piece};
use crate::client::Ask as _;
use protocol::{Pull, PullId};
use std::time::{Duration, Instant};
use ui::{
    pixel::{STEM_JOINS, STEM_MIDDLE, Stem, StemLight, StemRow, ring, spot_of},
    prelude::*,
};

const RING: f32 = 30.;
/// The middle of the first line of a pull request, from the top of its card.
const PULL: f32 = 21.;

/// The place of each piece on the branch. A change after a merge starts another branch.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Trunk {
    rows: Vec<Option<Stem>>,
    /// The first change of the last branch.
    starts: Option<usize>,
    /// The last merge.
    joins: Option<usize>,
    is_open: bool,
}

/// A merge that arrived while the user looked at the conversation.
pub(super) struct Merge {
    since: Instant,
    secs: f32,
}

impl Trunk {
    /// `waits` tells that a pull request is still open. `is_cut` tells that older messages are not on the page.
    fn of(pieces: &[Piece], waits: impl Fn(&PullId) -> bool, is_cut: bool) -> Self {
        let mut trunk = Self::default();
        let mut pulls: Vec<&PullId> = Vec::new();
        for (at, piece) in pieces.iter().enumerate() {
            let part = match piece {
                Piece::PastChanges { .. } | Piece::Changes { .. } | Piece::Delivery { .. } if !trunk.is_open => {
                    let is_change = !matches!(piece, Piece::Delivery { .. });
                    if is_cut && trunk.joins.is_none() && !is_change {
                        trunk.comes_from_above();
                        Some(Stem::Event)
                    } else {
                        pulls.clear();
                        trunk.starts = Some(at);
                        trunk.is_open = true;
                        Some(Stem::Starts)
                    }
                }
                Piece::PastChanges { .. } | Piece::Changes { .. } | Piece::Delivery { .. } => Some(Stem::Event),
                Piece::Merged { .. } if !trunk.is_open && !(is_cut && trunk.joins.is_none()) => None,
                Piece::Merged { .. } => {
                    if !trunk.is_open {
                        trunk.comes_from_above();
                    }
                    let is_last = !merges_again(pieces.get(at + 1..).unwrap_or_default())
                        && !pulls.iter().any(|pull| waits(pull));
                    trunk.is_open = !is_last;
                    trunk.joins = is_last.then_some(at).or(trunk.joins);
                    Some(if is_last { Stem::Joins } else { Stem::Event })
                }
                Piece::Opinion { .. } => trunk.is_open.then_some(Stem::Event),
                Piece::Checks { pull } => {
                    pulls.push(pull);
                    trunk.is_open.then_some(Stem::Event)
                }
                _ => trunk.is_open.then_some(Stem::Passes),
            };
            trunk.rows.push(part);
        }
        trunk
    }

    /// The first change is in the older messages.
    fn comes_from_above(&mut self) {
        self.rows.fill(Some(Stem::Passes));
        self.is_open = true;
    }
}

/// Another pull request of the same branch merges before the next change.
fn merges_again(after: &[Piece]) -> bool {
    let next = after.iter().find(|piece| {
        matches!(
            piece,
            Piece::Merged { .. } | Piece::PastChanges { .. } | Piece::Changes { .. } | Piece::Delivery { .. }
        )
    });
    matches!(next, Some(Piece::Merged { .. }))
}

/// Where the branch passes in a row: the middle of its icon.
fn middle(piece: &Piece) -> f32 {
    match piece {
        Piece::Changes { .. } => size::BUTTON_SMALL / 2.,
        _ => STEM_MIDDLE,
    }
}

impl ThreadView {
    /// Computes the branch again. A conversation beside a page has no room for it.
    pub(super) fn grow_branch(&mut self, is_cut: bool, cx: &App) {
        let waits = |pull: &PullId| cx.replica().pulls.get(pull).is_some_and(Pull::is_open);
        let is_alone = !self.is_beside();
        self.trunk = if is_alone { Trunk::of(&self.pieces, waits, is_cut) } else { Trunk::default() };
    }

    pub(super) fn is_branch_open(&self) -> bool {
        self.trunk.is_open
    }

    /// The merge came on the page. Its light goes down, then a ring opens around its line.
    pub(super) fn merge_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(joins) = self.trunk.joins.filter(|_| !motion::is_still(cx)) else { return };
        let (from, to) = self.way();
        let secs = StemLight::time(to - from);
        self.merge = Some(Merge { since: cx.background_executor().now(), secs });
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs_f32(secs)).await;
            this.update_in(cx, |this, window, cx| {
                let page = this.list.viewport_bounds();
                let is_seen = this.trunk.joins == Some(joins)
                    && this.list.bounds_for_item(joins).is_some_and(|row| page.intersects(&row));
                if let Some(row) = spot_of(STEM_JOINS, window, cx).filter(|_| is_seen) {
                    let at = (f32::from(row.left()) + size::ICON / 2., f32::from(row.top()) + STEM_MIDDLE);
                    ring(at, RING, cx.colors().hues.violet, window, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The part of the branch that is on the page, from its top to its end.
    fn way(&self) -> (f32, f32) {
        let page = self.list.viewport_bounds();
        let place = |row: Option<usize>, other: Pixels| {
            let row = row.and_then(|row| self.list.bounds_for_item(row));
            f32::from(row.map_or(other, |row| row.top() + px(STEM_MIDDLE)))
        };
        (place(self.trunk.starts, page.top()), place(self.trunk.joins, page.bottom()).min(page.bottom().into()))
    }

    pub(super) fn branch_light(&mut self, window: &Window, cx: &App) -> Option<StemLight> {
        let merge = self.merge.as_ref()?;
        let (from, to) = self.way();
        let gone = cx.background_executor().now().duration_since(merge.since).as_secs_f32();
        let light = StemLight { from, to, gone, secs: merge.secs };
        if light.is_over() {
            self.merge = None;
            return None;
        }
        window.request_animation_frame();
        Some(light)
    }

    pub(super) fn branch_row(&self, index: usize, below: f32, light: Option<StemLight>, cx: &App) -> Option<StemRow> {
        let part = (*self.trunk.rows.get(index)?)?;
        let is_last = self.trunk.is_open && index + 1 == self.trunk.rows.len();
        let is_merged = self.trunk.joins.is_some_and(|joins| index <= joins);
        // The light is for the last branch only.
        let light = light.filter(|_| self.trunk.starts.is_none_or(|starts| index >= starts));
        let piece = self.pieces.get(index)?;
        let (middle, lines) = match piece {
            Piece::Checks { .. } if !self.is_line(piece, cx) => (PULL, 1),
            Piece::Delivery { id, .. } => (STEM_MIDDLE, self.sent_lines(id, cx)),
            _ => (middle(piece), 1),
        };
        Some(StemRow { part, is_last, is_merged, middle, lines, below, light })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Stem::{Event, Joins, Passes, Starts};
    use protocol::{DeliveryId, ReviewerState};

    const SAY: Piece = Piece::Say { turn: 1, step: 0 };
    const CHANGED: Piece = Piece::PastChanges { turn: 1 };

    fn sent() -> Piece {
        Piece::Delivery { id: DeliveryId::from("d"), done: 1 }
    }

    fn checks(pull: &str) -> Piece {
        Piece::Checks { pull: PullId::from(pull) }
    }

    fn merged(pull: &str) -> Piece {
        Piece::Merged { pull: PullId::from(pull) }
    }

    fn rows(pieces: &[Piece], open: &[&str], is_cut: bool) -> Vec<Option<Stem>> {
        Trunk::of(pieces, |pull| open.contains(&pull.as_str()), is_cut).rows
    }

    #[test]
    fn the_branch_goes_from_the_first_change_to_the_merge() {
        let mut pieces = vec![SAY, CHANGED, SAY, CHANGED, sent(), checks("a"), SAY];
        let on = [None, Some(Starts), Some(Passes), Some(Event), Some(Event), Some(Event), Some(Passes)];
        assert_eq!(rows(&pieces, &["a"], false), on);
        pieces.extend([merged("a"), SAY]);
        let all = rows(&pieces, &[], false);
        assert_eq!(all[..7], on);
        assert_eq!(all[7..], [Some(Joins), None]);
        assert_eq!(rows(&[SAY, SAY], &[], false), [None, None]);
    }

    #[test]
    fn what_a_colleague_says_has_its_place_until_the_merge() {
        let said = || Piece::Opinion { pull: PullId::from("a"), by: "ada".into(), state: ReviewerState::Approved };
        let pieces = [CHANGED, sent(), checks("a"), said(), merged("a"), said()];
        assert_eq!(rows(&pieces, &[], false)[2..], [Some(Event), Some(Event), Some(Joins), None]);
    }

    #[test]
    fn the_branch_waits_for_all_its_pull_requests() {
        let pieces = [CHANGED, sent(), checks("a"), checks("b"), merged("a")];
        assert_eq!(rows(&pieces, &["b"], false).last(), Some(&Some(Event)));
        let pieces = [CHANGED, sent(), checks("a"), checks("b"), merged("a"), SAY, merged("b")];
        assert_eq!(rows(&pieces, &[], false)[4..], [Some(Event), Some(Passes), Some(Joins)]);
    }

    #[test]
    fn a_change_after_a_merge_starts_another_branch() {
        let pieces = [CHANGED, sent(), checks("a"), merged("a"), SAY, CHANGED, SAY];
        let on = [Some(Starts), Some(Event), Some(Event), Some(Joins), None, Some(Starts), Some(Passes)];
        assert_eq!(rows(&pieces, &[], false), on);
    }

    #[test]
    fn a_page_without_the_older_messages_has_the_end_of_the_branch() {
        assert_eq!(rows(&[SAY, merged("a"), SAY], &[], true), [Some(Passes), Some(Joins), None]);
        assert_eq!(rows(&[SAY, sent(), checks("a")], &["a"], true), [Some(Passes), Some(Event), Some(Event)]);
        assert_eq!(rows(&[SAY, merged("a"), SAY], &[], false), [None; 3]);
    }
}
