//! The memory of a process of the app that is not normal: over its limit for some minutes, or a rise that never goes
//! back down. Each one becomes an error of the app, so the maintainer studies it.

use crate::memory;
use protocol::{MemoryKind, MemoryLimit, MemoryWatch, ProcessMemory, size};
use std::{collections::VecDeque, fmt::Write as _};

/// A process over its limit for a shorter time only had a peak of work.
const OVER_MINUTES: usize = 3;
/// The most minutes that a check can read.
const KEPT: usize = 120;
/// A rise compares the lowest point of each part of its time, so a peak of work does not count.
const PARTS: usize = 4;

/// The checks of one process, in bytes. `None` turns a check off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watch {
    pub limit: Option<u64>,
    pub rise: Option<u64>,
    pub minutes: usize,
}

impl Watch {
    /// The checks of the settings for a process with this limit.
    pub fn new(limit: MemoryLimit, settings: &MemoryWatch) -> Self {
        let computer = memory::computer().unwrap_or(0);
        let minutes = (settings.rise_mins as usize).clamp(PARTS * 2, KEPT);
        Self { limit: limit.bytes(computer), rise: settings.rise.bytes(computer), minutes }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Anomaly {
    Over {
        bytes: u64,
        limit: u64,
    },
    /// The lowest point of each part of the time, from the oldest.
    Rises {
        floors: [u64; PARTS],
        minutes: usize,
    },
}

/// The measures of one process, one each minute.
#[derive(Debug, Default)]
pub struct Watcher {
    points: VecDeque<u64>,
    over: bool,
    rises: bool,
}

impl Watcher {
    /// Adds the measure of one minute. The answer has the anomalies that start with it: one that continues comes once.
    pub fn add(&mut self, bytes: u64, watch: &Watch) -> Vec<Anomaly> {
        self.points.push_back(bytes);
        if self.points.len() > KEPT {
            self.points.pop_front();
        }
        let points = self.points.make_contiguous();
        let over = watch.limit.and_then(|limit| over(points, limit));
        let rises = watch.rise.and_then(|rise| rises(points, rise, watch.minutes));
        let mut found = Vec::new();
        for (anomaly, known) in [(over, &mut self.over), (rises, &mut self.rises)] {
            if let Some(anomaly) = &anomaly
                && !*known
            {
                found.push(anomaly.clone());
            }
            *known = anomaly.is_some();
        }
        found
    }
}

fn over(points: &[u64], limit: u64) -> Option<Anomaly> {
    let last = points.get(points.len().checked_sub(OVER_MINUTES)?..)?;
    let lowest = last.iter().copied().min()?;
    (lowest > limit).then_some(Anomaly::Over { bytes: *last.last()?, limit })
}

fn rises(points: &[u64], rise: u64, minutes: usize) -> Option<Anomaly> {
    let part = minutes / PARTS;
    // The newest minutes count, so the oldest ones that do not fill a part go.
    let last = points.get(points.len().checked_sub(part * PARTS).filter(|_| part > 0)?..)?;
    let mut floors = [0; PARTS];
    for (floor, chunk) in floors.iter_mut().zip(last.chunks_exact(part)) {
        *floor = chunk.iter().copied().min()?;
    }
    let climbs = floors.windows(2).all(|pair| pair[1] > pair[0]);
    (climbs && floors[PARTS - 1] - floors[0] >= rise).then_some(Anomaly::Rises { floors, minutes })
}

/// A process of the app that checks its own memory. Each one has its own errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watched {
    Window,
    Engine,
}

impl Watched {
    fn name(self) -> &'static str {
        match self {
            Self::Window => "window",
            Self::Engine => "engine",
        }
    }
}

/// `true` for the code of an anomaly of the memory.
pub fn is_anomaly(code: &str) -> bool {
    ["memory.over.", "memory.rise."].iter().any(|start| code.starts_with(start))
}

/// The text of the error, with the kinds of memory of the process now.
pub fn describe(anomaly: &Anomaly, process: Watched, memory: &ProcessMemory) -> String {
    let process = process.name();
    let megabytes = |bytes: u64| size(u32::try_from(bytes >> 20).unwrap_or(u32::MAX));
    let mut text = match anomaly {
        Anomaly::Over { bytes, limit } => format!(
            "The {process} process uses {}, more than its limit of {} for {OVER_MINUTES} minutes.",
            megabytes(*bytes),
            megabytes(*limit)
        ),
        Anomaly::Rises { floors, minutes } => {
            let floors: Vec<String> = floors.iter().map(|floor| megabytes(*floor)).collect();
            format!(
                "The memory of the {process} process rose during {minutes} minutes and never went back down. Lowest point of \
                 each quarter: {}.",
                floors.join(", ")
            )
        }
    };
    let kinds: Vec<String> = memory
        .kinds
        .iter()
        .map(|(kind, bytes)| {
            let name = match kind {
                MemoryKind::Data => "data",
                MemoryKind::Graphics => "display",
                MemoryKind::Code => "code",
                MemoryKind::Files => "files",
            };
            format!("{name} {}", megabytes(*bytes))
        })
        .collect();
    let _ = write!(text, " Now: {}.", kinds.join(", "));
    text
}

/// Writes the anomaly as an error of the app.
pub fn report(anomaly: &Anomaly, process: Watched, memory: &ProcessMemory) {
    let error = describe(anomaly, process, memory);
    match (anomaly, process) {
        (Anomaly::Over { .. }, Watched::Window) => {
            tracing::error!(code = "memory.over.window", %error, "A process of the app stays over its limit of memory");
        }
        (Anomaly::Over { .. }, Watched::Engine) => {
            tracing::error!(code = "memory.over.engine", %error, "A process of the app stays over its limit of memory");
        }
        (Anomaly::Rises { .. }, Watched::Window) => {
            tracing::error!(code = "memory.rise.window", %error, "The memory of a process of the app only rises");
        }
        (Anomaly::Rises { .. }, Watched::Engine) => {
            tracing::error!(code = "memory.rise.engine", %error, "The memory of a process of the app only rises");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    fn watch(limit: Option<u64>, rise: Option<u64>) -> Watch {
        Watch { limit: limit.map(|mb| mb * MB), rise: rise.map(|mb| mb * MB), minutes: 8 }
    }

    fn play(points: &[u64], watch: &Watch) -> Vec<(usize, Anomaly)> {
        let mut watcher = Watcher::default();
        let found = points.iter().enumerate().flat_map(|(minute, mb)| {
            watcher.add(mb * MB, watch).into_iter().map(move |anomaly| (minute, anomaly)).collect::<Vec<_>>()
        });
        found.collect()
    }

    #[test]
    fn a_process_over_its_limit_for_three_minutes_comes_once() {
        let watch = watch(Some(500), None);
        let found = play(&[400, 600, 400, 600, 610, 620, 630, 640], &watch);
        assert_eq!(found, [(5, Anomaly::Over { bytes: 620 * MB, limit: 500 * MB })], "a peak does not count");
        let again = play(&[600, 600, 600, 400, 600, 600, 600], &watch);
        assert_eq!(again.iter().map(|(minute, _)| *minute).collect::<Vec<_>>(), [2, 6], "it comes back after a fall");
    }

    #[test]
    fn a_rise_is_a_floor_higher_in_each_quarter() {
        let watch = watch(None, Some(200));
        let leak = [300, 340, 380, 420, 460, 500, 540, 580];
        assert_eq!(
            play(&leak, &watch),
            [(7, Anomaly::Rises { floors: [300, 380, 460, 540].map(|mb| mb * MB), minutes: 8 })]
        );
        let work = [300, 900, 300, 900, 300, 900, 300, 900];
        assert!(play(&work, &watch).is_empty(), "the work goes back down");
        let small = [300, 310, 320, 330, 340, 350, 360, 370];
        assert!(play(&small, &watch).is_empty(), "the rise is under the setting");
        let back = [300, 340, 380, 420, 460, 500, 540, 300];
        assert!(play(&back, &watch).is_empty(), "the last quarter went back down");
    }

    #[test]
    fn a_check_without_a_limit_says_nothing() {
        let points: Vec<u64> = (0..20).map(|minute| 1000 + minute * 100).collect();
        assert!(play(&points, &watch(None, None)).is_empty());
    }

    #[test]
    fn the_text_says_the_process_the_numbers_and_the_kinds() {
        let memory = ProcessMemory {
            kinds: vec![(MemoryKind::Data, 520 * MB), (MemoryKind::Graphics, 110 * MB)],
            peak_bytes: 0,
        };
        let rises = Anomaly::Rises { floors: [310, 420, 560, 720].map(|mb| mb * MB), minutes: 60 };
        assert!(is_anomaly("memory.rise.window") && !is_anomaly("memory.full"));
        assert_eq!(
            describe(&rises, Watched::Window, &memory),
            "The memory of the window process rose during 60 minutes and never went back down. Lowest point of each \
             quarter: 310 MB, 420 MB, 560 MB, 720 MB. Now: data 520 MB, display 110 MB."
        );
        let over = Anomaly::Over { bytes: 1300 * MB, limit: 1024 * MB };
        assert!(
            describe(&over, Watched::Engine, &memory)
                .starts_with("The engine process uses 1.3 GB, more than its limit of 1 GB")
        );
    }
}
