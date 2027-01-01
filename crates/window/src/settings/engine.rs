//! The process that runs the threads for all the windows.

use super::{
    SettingsPage,
    row::{Group, Line, group, switch},
};
use crate::{client::Ask as _, words};
use protocol::{EngineStats, ProcessMemory};
use std::time::Duration;
use ui::prelude::*;

/// The slowest operations are enough.
const TIMINGS: usize = 6;

/// A time in microseconds.
fn time(micros: u64) -> String {
    match micros {
        0..1_000 => format!("{micros} µs"),
        1_000..1_000_000 => {
            let ms = micros as f64 / 1e3;
            format!("{} ms", if ms < 10. { format!("{ms:.1}") } else { format!("{ms:.0}") })
        }
        _ => format!("{:.1} s", micros as f64 / 1e6),
    }
}

/// Where the memory is in the scroll of the section: after its title and the first group.
pub const MEMORY: usize = 2;

impl SettingsPage {
    pub(super) fn engine(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let trace = switch(
            "trace",
            "Record the timings",
            "For a slow screen. It fills the disk.",
            self.settings(cx).trace,
            self.set(|s, on| s.trace = on, cx),
        );
        let fact = |name: &'static str, detail: &'static str, value: String| {
            Line::new(name, detail).control(setting_value(value, cx))
        };
        let Some(stats) = &self.stats else { return vec![group("To find a fault", [trace]), self.memory(cx)] };
        let since = cx.now() - Duration::from_secs(stats.uptime_secs);
        let since = match words::same_day(since, cx.now(), cx.zone()) {
            true => words::time(since, cx.zone()),
            false => words::date(since, cx.zone()),
        };
        let memory = self.memory.as_ref();
        let window = memory.and_then(|report| report.window.as_ref()).map_or(0, ProcessMemory::bytes);
        let own = memory.map_or(stats.memory_bytes, |report| report.engine.bytes() + window);
        let mut groups = vec![
            group(
                "Now",
                [
                    fact("Running since", "", since),
                    fact("Agents", "The programs of Claude Code that run", stats.claude_processes.to_string()),
                    fact("Memory", "Engine and windows", words::bytes(own)),
                    fact("Long outputs on the disk", "", words::bytes(stats.blob_bytes)),
                ],
            ),
            self.memory(cx),
            group("To find a fault", [trace]),
            group(
                "Details",
                [
                    fact("Conversations and settings on the disk", "", words::bytes(stats.db_bytes)),
                    fact("Open windows", "", stats.windows.to_string()),
                    fact("Stored changes", "", words::thousands(stats.journal_rows)),
                    fact("Process", "The number of the engine in the system", stats.pid.to_string()),
                ],
            ),
        ];
        if !stats.timings.is_empty() {
            groups.push(self.timings(stats, cx));
        }
        groups
    }

    /// The operations by their slowest time. One in a hundred takes longer than the value at the right.
    fn timings(&self, stats: &EngineStats, cx: &App) -> Group {
        let mut timings: Vec<_> = stats.timings.iter().collect();
        timings.sort_by_key(|(_, _, _, worst)| std::cmp::Reverse(*worst));
        let rows = timings.into_iter().take(TIMINGS).map(|(name, count, half, worst)| {
            let detail = format!("{} times, usually {}", words::thousands(*count), time(*half));
            Line::new(name.clone(), detail).control(setting_value(time(*worst), cx))
        });
        group("Slowest operations", rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_has_its_unit() {
        assert_eq!([240, 4_200, 38_000, 1_250_000].map(time), ["240 µs", "4.2 ms", "38 ms", "1.2 s"]);
    }
}
