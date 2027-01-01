//! An error that is corrected while the user looks at the page: its creature bursts, and a ring opens at its row.

use super::{
    FaultsPage,
    facts::{self, Entry},
    list::{mark, row_id},
};
use crate::client::Ask as _;
use protocol::{FaultId, FaultState};
use std::collections::HashMap;
use ui::{
    pixel::{burst, ring, spot_of},
    prelude::*,
};

const RING: f32 = 24.;

/// The state of each error at the last look, and the ones that were corrected since the last picture.
#[derive(Default)]
pub struct Fixed {
    states: HashMap<FaultId, FaultState>,
    /// With true when the list showed the row before its new order.
    new: Vec<(FaultId, bool)>,
}

impl FaultsPage {
    /// Finds the errors that are corrected since the last look, before the list takes its new order. The first state
    /// moves nothing.
    pub(super) fn follow_fixed(&mut self, is_first: bool, cx: &App) {
        let states = cx.replica().faults.values().map(|fault| (fault.id.clone(), fault.state)).collect();
        let before = std::mem::replace(&mut self.fixed.states, states);
        let is_new = |(id, state): &(&FaultId, &FaultState)| {
            **state == FaultState::Fixed && before.get(*id).is_some_and(|state| state.is_open())
        };
        if is_first || !self.is_shown {
            self.fixed.new.clear();
        } else {
            let new: Vec<_> = self.fixed.states.iter().filter(is_new).map(|(id, _)| id.clone()).collect();
            let new = new.into_iter().map(|id| (self.row_of(&id).is_some(), id)).map(|(seen, id)| (id, seen));
            self.fixed.new.extend(new.collect::<Vec<_>>());
        }
    }

    /// The place of a row that the list shows.
    fn row_of(&self, id: &FaultId) -> Option<Bounds<Pixels>> {
        let is_it = |entry: &Entry| matches!(entry, Entry::Fault(own) if own == id);
        let row = self.list.bounds_for_item(self.entries.iter().position(is_it)?)?;
        self.list.viewport_bounds().contains(&row.center()).then_some(row)
    }

    /// Bursts the creatures of the errors that are corrected, from their place in the last picture.
    pub(super) fn burst_fixed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (id, was_seen) in std::mem::take(&mut self.fixed.new) {
            let Some(fault) = cx.replica().faults.get(&id) else { continue };
            let title: SharedString = facts::headline(&fault.last.message).0.to_string().into();
            let mark = mark(fault);
            let is_open = self.open.as_ref().is_some_and(|open| open.id == id);
            let open = is_open.then(|| spot_of(creature_of(None), window, cx)).flatten();
            let place = creature_of(Some(&row_id(&id)));
            let row = was_seen.then(|| spot_of(place.clone(), window, cx)).flatten();
            let page = cx.weak_entity();
            // Nothing flies while the window draws.
            window.defer(cx, move |window, cx| {
                let corner = |place: Bounds<Pixels>| (f32::from(place.left()), f32::from(place.top()));
                if let Some(place) = open {
                    burst(&mark.creature(title.clone(), true), corner(place), |_, _| {}, window, cx);
                }
                let Some(row) = row else { return };
                let lands = move |window: &mut Window, cx: &mut App| {
                    let is_seen = page.upgrade().is_some_and(|page| page.read(cx).row_of(&id).is_some());
                    let now = is_seen.then(|| spot_of(place, window, cx)).flatten();
                    let middle = now.unwrap_or(row).center();
                    ring((middle.x.into(), middle.y.into()), RING, cx.colors().added, window, cx);
                };
                burst(&mark.creature(title, false), corner(row), lands, window, cx);
            });
        }
    }
}
