use crate::lock;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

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

/// The runs of one version that its file keeps. The oldest goes first.
const RUNS: usize = 10;
/// The versions that the folder keeps.
const VERSIONS: usize = 5;
/// Fewer measures give a percentile that moves with chance.
const MEASURES: u64 = 200;
/// A smaller change is not seen by the user.
const FELT_US: u64 = 1_000;
/// The runs of the new version that must each be slower. One run can share the machine with a heavy build.
const RUNS_THAT_AGREE: usize = 2;

/// The measures of one run, as pairs of a bucket and its count.
type Sparse = HashMap<String, Vec<(u16, u32)>>;

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    runs: Vec<(i64, Sparse)>,
}

/// An operation that the version before did faster. The times are the 95th percentile in microseconds.
#[derive(Debug, PartialEq)]
pub struct Slower {
    pub name: String,
    pub before_us: u64,
    pub now_us: u64,
}

impl Timings {
    fn sparse(&self) -> Sparse {
        let all = lock(&self.0);
        let pairs = |h: &Histogram| {
            h.buckets
                .iter()
                .enumerate()
                .filter(|(_, count)| **count > 0)
                .map(|(at, count)| (at as u16, *count))
                .collect()
        };
        all.iter().map(|(name, h)| (name.to_string(), pairs(h))).collect()
    }
}

/// Writes this run in the file of its version, then compares each run of the version with the version before it.
pub fn keep(timings: &Timings, folder: &Path, build: &str, run: i64, percent: u32) -> io::Result<Option<Slower>> {
    fs::create_dir_all(folder)?;
    let file = folder.join(format!("{}.json", build.replace(['/', '\\'], "-")));
    let mut kept = read(&file);
    kept.runs.retain(|(started, _)| *started != run);
    kept.runs.push((run, timings.sparse()));
    let extra = kept.runs.len().saturating_sub(RUNS);
    kept.runs.drain(..extra);
    fs::write(&file, serde_json::to_vec(&kept)?)?;
    let mut others = versions(folder, &file);
    let extra = others.len().saturating_sub(VERSIONS - 1);
    others.drain(..extra).for_each(|old| drop(fs::remove_file(old)));
    let Some(before) = others.last() else { return Ok(None) };
    let before = read(before);
    Ok(slowest(&kept, &merged(before.runs.iter().map(|(_, run)| run)), percent))
}

fn read(file: &Path) -> Kept {
    fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The files of the other versions, from the oldest write.
fn versions(folder: &Path, own: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut files: Vec<_> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path != own && path.extension().is_some_and(|extension| extension == "json"))
        .filter_map(|path| Some((fs::metadata(&path).ok()?.modified().ok()?, path)))
        .collect();
    files.sort();
    files.into_iter().map(|(_, path)| path).collect()
}

fn merged<'a>(runs: impl IntoIterator<Item = &'a Sparse>) -> HashMap<String, Histogram> {
    let mut all: HashMap<String, Histogram> = HashMap::new();
    for (name, pairs) in runs.into_iter().flatten() {
        let histogram = all.entry(name.clone()).or_default();
        for (at, count) in pairs.iter().filter(|(at, _)| usize::from(*at) < BUCKETS) {
            histogram.count += u64::from(*count);
            histogram.buckets[usize::from(*at)] = histogram.buckets[usize::from(*at)].saturating_add(*count);
        }
    }
    all
}

/// The operation closest to the cause. A span that holds a slower one is slower too, so the shortest one is kept.
fn slowest(kept: &Kept, before: &HashMap<String, Histogram>, percent: u32) -> Option<Slower> {
    let mut runs: HashMap<String, Vec<Slower>> = HashMap::new();
    for (_, run) in &kept.runs {
        for found in slower(&merged([run]), before, percent) {
            runs.entry(found.name.clone()).or_default().push(found);
        }
    }
    runs.into_values()
        .filter(|slower_runs| slower_runs.len() >= RUNS_THAT_AGREE)
        .filter_map(|slower_runs| slower_runs.into_iter().min_by_key(|found| found.now_us))
        .min_by(|a, b| (a.now_us, &a.name).cmp(&(b.now_us, &b.name)))
}

fn slower(now: &HashMap<String, Histogram>, before: &HashMap<String, Histogram>, percent: u32) -> Vec<Slower> {
    let mut found: Vec<_> = now
        .iter()
        .filter_map(|(name, now)| {
            let before = before.get(name).filter(|before| before.count >= MEASURES && now.count >= MEASURES)?;
            let (before_us, now_us) = (before.percentile(95.0), now.percentile(95.0));
            let grown = now_us.saturating_sub(before_us);
            (grown >= FELT_US && grown * 100 > before_us * u64::from(percent)).then(|| Slower {
                name: name.clone(),
                before_us,
                now_us,
            })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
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

    fn run(folder: &Path, build: &str, run: i64, spans: &[(&'static str, u64)]) -> Option<Slower> {
        let timings = Timings::default();
        for (name, micros) in spans {
            for _ in 0..MEASURES {
                timings.add(name, Duration::from_micros(*micros));
            }
        }
        for _ in 0..MEASURES / 2 {
            timings.add("rare", Duration::from_micros(spans[0].1));
        }
        let slower = keep(&timings, folder, build, run, 50).unwrap();
        // The order of the versions comes from the time of their last write.
        std::thread::sleep(Duration::from_millis(20));
        slower
    }

    #[test]
    fn a_version_that_is_slower_in_two_runs_says_it() {
        let folder = tempfile::tempdir().unwrap();
        let frame = |micros| [("frame", micros)];
        assert_eq!(run(folder.path(), "0.1.0", 1, &frame(2_000)), None, "the first version has nothing to compare");
        assert_eq!(run(folder.path(), "0.2.0", 1, &frame(2_500)), None, "a small change is chance");
        assert_eq!(run(folder.path(), "0.3.0", 1, &frame(5_000)), None, "one run can share the machine with a build");
        assert_eq!(run(folder.path(), "0.3.0", 2, &frame(2_500)), None, "the next run is fast again");
        let slower = run(folder.path(), "0.3.0", 3, &frame(5_000)).unwrap();
        assert_eq!(slower.name, "frame", "a rare one proves nothing");
        assert!((2_340..=2_500).contains(&slower.before_us), "{slower:?}");
    }

    #[test]
    fn a_span_that_holds_a_slower_one_gives_no_second_error() {
        let folder = tempfile::tempdir().unwrap();
        let spans = |commit| [("decide", commit + 300), ("commit", commit)];
        run(folder.path(), "0.1.0", 1, &spans(400));
        run(folder.path(), "0.2.0", 1, &spans(6_000));
        assert_eq!(run(folder.path(), "0.2.0", 2, &spans(6_000)).map(|slower| slower.name).as_deref(), Some("commit"));
    }

    #[test]
    fn the_folder_keeps_a_few_versions_and_a_version_keeps_a_few_runs() {
        let folder = tempfile::tempdir().unwrap();
        for at in 0..VERSIONS + 2 {
            run(folder.path(), &format!("0.{at}.0"), 1, &[("frame", 2_000)]);
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), VERSIONS);
        let timings = Timings::default();
        timings.add("frame", Duration::from_micros(10));
        let file = folder.path().join("0.9.0.json");
        for run in 0..RUNS as i64 + 3 {
            keep(&timings, folder.path(), "0.9.0", run, 50).unwrap();
            keep(&timings, folder.path(), "0.9.0", run, 50).unwrap();
        }
        assert_eq!(read(&file).runs.len(), RUNS, "a run writes over its own measures");
    }
}
