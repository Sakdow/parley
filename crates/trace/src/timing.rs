use crate::lock;
use std::{collections::HashMap, sync::Mutex, time::Duration};

/// 16 buckets for each power of two, so a percentile is exact to 6%.
const PARTS: u32 = 16;
const BUCKETS: usize = 40 * PARTS as usize;

/// How long each named operation takes, since the start of the process.
#[derive(Default)]
pub struct Timings(Mutex<HashMap<&'static str, Histogram>>);

struct Histogram {
    count: u64,
    buckets: Box<[u32; BUCKETS]>,
}

impl Default for Histogram {
    fn default() -> Self {
        Self { count: 0, buckets: Box::new([0; BUCKETS]) }
    }
}

fn bucket(micros: u64) -> usize {
    if micros < PARTS as u64 {
        return micros as usize;
    }
    let power = micros.ilog2();
    let part = (micros >> (power - PARTS.ilog2())) as u32 - PARTS;
    (((power - PARTS.ilog2() + 1) * PARTS + part) as usize).min(BUCKETS - 1)
}

fn value(bucket: usize) -> u64 {
    let (row, part) = (bucket as u32 / PARTS, bucket as u64 % PARTS as u64);
    if row == 0 { part } else { (PARTS as u64 + part) << (row - 1) }
}

impl Histogram {
    fn percentile(&self, percent: f64) -> u64 {
        let wanted = (self.count as f64 * percent / 100.0).ceil() as u64;
        let mut seen = 0;
        for (index, count) in self.buckets.iter().enumerate() {
            seen += *count as u64;
            if seen >= wanted {
                return value(index);
            }
        }
        0
    }
}

impl Timings {
    pub fn add(&self, name: &'static str, took: Duration) {
        let mut all = lock(&self.0);
        let histogram = all.entry(name).or_default();
        histogram.count += 1;
        let bucket = &mut histogram.buckets[bucket(took.as_micros() as u64)];
        *bucket = bucket.saturating_add(1);
    }

    /// The operations from the one that takes the most time in total.
    pub fn read(&self) -> Vec<(String, u64, u64, u64)> {
        let all = lock(&self.0);
        let mut rows: Vec<_> =
            all.iter().map(|(name, h)| (name.to_string(), h.count, h.percentile(50.0), h.percentile(99.0))).collect();
        rows.sort_by_key(|(_, count, median, _)| std::cmp::Reverse(count * median.max(&1)));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bucket_is_close_to_its_value() {
        for micros in [0, 1, 15, 16, 17, 100, 999, 6_900, 1_000_000, 90_000_000] {
            let near = value(bucket(micros));
            assert!(near <= micros && (micros - near) * 16 <= micros.max(1), "{micros} gives {near}");
        }
    }

    #[test]
    fn percentiles_follow_the_durations() {
        let timings = Timings::default();
        for micros in 1..=1000 {
            timings.add("frame", Duration::from_micros(micros));
        }
        let (name, count, median, high) = timings.read().remove(0);
        assert_eq!((name.as_str(), count), ("frame", 1000));
        assert!((470..=500).contains(&median), "{median}");
        assert!((930..=990).contains(&high), "{high}");
    }
}
