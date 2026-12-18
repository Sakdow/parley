use crate::cache::Cache;
use crate::changes::{Change, count_lines};
use crate::import::Imports;
use crate::part::{Part, lang, part};
use crate::resolver::Resolver;
use crate::source::Source;
use crate::words::Needles;
use aho_corasick::AhoCorasick;
use rayon::prelude::*;
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};

/// The files of code that the pull request does not change.
pub fn unchanged(files: &[String], changes: &[Change]) -> Vec<String> {
    let changed: HashSet<&str> = changes.iter().map(|change| change.diff.path.as_str()).collect();
    let code = |path: &String| matches!(part(path), Part::Source(_) | Part::Sql | Part::Test);
    files.iter().filter(|path| code(path) && !changed.contains(path.as_str())).cloned().collect()
}

/// Finds the files that can import a changed file, before the parse.
pub fn marks(changes: &[Change], before: &Resolver, after: &Resolver) -> Option<AhoCorasick> {
    let old = changes.iter().filter_map(|change| change.before.as_ref()).flat_map(|read| before.marks(&read.path));
    let new = changes.iter().filter_map(|change| change.after.as_ref()).flat_map(|read| after.marks(&read.path));
    AhoCorasick::new(old.chain(new).collect::<BTreeSet<_>>()).ok()
}

pub struct Scan {
    /// The number of lines of each source file.
    pub lines: Vec<(String, u32)>,
    pub imports: Vec<(String, Imports)>,
    /// The number of files that contain each removed name.
    pub uses: Vec<AtomicU32>,
}

#[tracing::instrument(skip_all, fields(files = files.len(), is_whole))]
pub fn scan(
    source: &dyn Source,
    files: &[String],
    cache: &Cache,
    needles: &Needles,
    is_whole: bool,
    marks: Option<&AhoCorasick>,
) -> Scan {
    let uses: Vec<AtomicU32> = std::iter::repeat_with(AtomicU32::default).take(needles.count()).collect();
    let read: Vec<(String, u32, Option<Imports>)> = files
        .par_iter()
        .filter_map(|path| {
            let text = source.read(path)?;
            count_uses(&text, needles, &uses);
            let lang = lang(path)?;
            let is_wanted = is_whole || marks.is_some_and(|marks| marks.is_match(&*text));
            Some((path.clone(), count_lines(&text), is_wanted.then(|| cache.imports(lang, &text))))
        })
        .collect();
    let mut scan = Scan { lines: Vec::with_capacity(read.len()), imports: Vec::new(), uses };
    for (path, lines, imports) in read {
        scan.imports.extend(imports.map(|imports| (path.clone(), imports)));
        scan.lines.push((path, lines));
    }
    scan
}

pub fn count_in_changes(changes: &[Change], needles: &Needles, uses: &[AtomicU32]) {
    changes
        .par_iter()
        .filter(|change| matches!(change.part, Part::Source(_) | Part::Sql | Part::Test))
        .filter_map(|change| change.before.as_ref())
        .for_each(|read| count_uses(&read.text, needles, uses));
}

fn count_uses(text: &str, needles: &Needles, uses: &[AtomicU32]) {
    let mut names = HashSet::new();
    needles.find(text, |name, _| {
        if names.insert(name) {
            uses[name].fetch_add(1, Ordering::Relaxed);
        }
    });
}
