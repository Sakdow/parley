use std::{fmt, time::Duration};

/// One frame at 144 Hz.
pub const BUDGET: Duration = Duration::from_nanos(1_000_000_000 / 144);

/// How long the processor took for each frame: the state, the layout and the list of what to paint.
pub struct Frames(Vec<Duration>);

impl Frames {
    pub fn new(mut times: Vec<Duration>) -> Self {
        times.sort_unstable();
        Self(times)
    }

    /// The frames of several measures, as one measure.
    pub fn join(all: impl IntoIterator<Item = Frames>) -> Self {
        Self::new(all.into_iter().flat_map(|frames| frames.0).collect())
    }

    pub fn percentile(&self, percent: f64) -> Duration {
        let index = (self.0.len() as f64 * percent / 100.).ceil() as usize;
        self.0.get(index.saturating_sub(1)).copied().unwrap_or_default()
    }

    /// The share of the frames that end in their time.
    pub fn on_time(&self) -> f64 {
        let good = self.0.iter().filter(|time| **time <= BUDGET).count();
        good as f64 / self.0.len().max(1) as f64
    }
}

impl fmt::Display for Frames {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "median {:.2?}, p99 {:.2?}, worst {:.2?}, {:.1}% on time at 144 Hz",
            self.percentile(50.),
            self.percentile(99.),
            self.percentile(100.),
            self.on_time() * 100.
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slow_frame_is_late() {
        let frames = Frames::new([1, 2, 3, 20].map(Duration::from_millis).to_vec());
        assert_eq!(frames.percentile(50.), Duration::from_millis(2));
        assert_eq!(frames.percentile(100.), Duration::from_millis(20));
        assert_eq!(frames.on_time(), 0.75);
    }
}
