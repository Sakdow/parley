//! The updates of the app, from false releases. Nothing is downloaded.

use crate::{Demo, Later};
use protocol::{wire::FromEngine, *};
use std::time::Duration;

/// The time between two parts of the download.
const PACE: Duration = Duration::from_millis(250);
/// The parts of the download, from 0 to 100. The network stops for a moment in the middle.
const PARTS: [u8; 14] = [4, 11, 19, 28, 37, 46, 52, 53, 55, 64, 74, 85, 94, 100];

impl Demo {
    pub(crate) fn look_for_update(&mut self, take: bool) -> (Vec<FromEngine>, Result<(), Refusal>) {
        let now = self.now;
        let live = |state, failed| Live::Update(AppUpdate { state, failed, looked_at: Some(now) });
        let Some(version) = self.twist.release.clone() else {
            return (vec![FromEngine::Live(live(UpdateState::None, None))], Ok(()));
        };
        let offered = UpdateState::Offered { version: version.clone() };
        if !take {
            return (vec![FromEngine::Live(live(offered, None))], Ok(()));
        }
        let running = |step| live(UpdateState::Running { version: version.clone(), step }, None);
        let first = running(UpdateStep::Downloading { percent: None });
        let mut after = Duration::ZERO;
        for percent in PARTS {
            after += PACE;
            if percent > 50 && self.twist.no_release.is_some() {
                let state = if self.state.settings.update.automatic { UpdateState::None } else { offered };
                self.after(after, Later::Live(Box::new(live(state, self.twist.no_release.clone()))));
                return (vec![FromEngine::Live(first)], Ok(()));
            }
            let step = UpdateStep::Downloading { percent: Some(percent) };
            self.after(after, Later::Live(Box::new(running(step))));
        }
        for step in [UpdateStep::Checking, UpdateStep::Installing] {
            self.after(after, Later::Live(Box::new(running(step))));
        }
        after += PACE;
        self.after(after, Later::Live(Box::new(live(UpdateState::Ready { version }, None))));
        (vec![FromEngine::Live(first)], Ok(()))
    }
}
