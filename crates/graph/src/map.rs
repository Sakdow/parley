use crate::cache::Cache;
use crate::changes;
use crate::levels::{Levels, Versions, importers, levels};
use crate::links::Graph;
use crate::part::{Part, lang, part};
use crate::points;
use crate::removed::{self, Found};
use crate::resolver::Resolver;
use crate::risk::{Fact, risk};
use crate::scan::{count_in_changes, marks, scan, unchanged};
use crate::source::Source;
use crate::structure::structure;
use crate::words::{Needles, is_common};
use protocol::{Anchor, ArchMap, FileDiff, Link, Module, Point, PointKind, RemovedName};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

/// With more modules, the map groups the files by folder.
pub const MAX_MODULES: usize = 40;
/// The id of the module that holds the changed tests. It has no link.
pub const TESTS: &str = "@tests";
/// The id of the module that holds the changed documents. It has no link.
pub const DOCS: &str = "@docs";

/// A repository with more source files shows only the changed files and the files that a link joins to them.
const WHOLE_FILES: usize = 400;
const MAX_REMOVED: usize = 300;
const MAX_POINTS: usize = 200;

pub struct MapInput<'a> {
    pub before: &'a dyn Source,
    pub after: &'a dyn Source,
    /// All the differences between the two versions. The other files are equal, and the map reads them once.
    pub files: &'a [FileDiff],
    /// The repositories that can read a name that the pull request removes.
    pub others: &'a [Other<'a>],
}

pub struct Other<'a> {
    pub name: &'a str,
    pub source: &'a dyn Source,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub max_modules: usize,
    pub cache: Arc<Cache>,
    /// Removed names that the user does not want to see. They make no point.
    pub ignored_names: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self { max_modules: MAX_MODULES, cache: Arc::default(), ignored_names: Vec::new() }
    }
}

/// Computes the map of a pull request. It uses all the cores, so call it outside the async threads.
#[tracing::instrument(skip_all, fields(files = input.files.len(), repos = input.others.len()))]
pub fn map(input: MapInput, options: &Options) -> ArchMap {
    let started = Instant::now();
    let (old_files, new_files) = rayon::join(|| input.before.files(), || input.after.files());
    let (old_resolver, new_resolver) =
        rayon::join(|| Resolver::new(input.before, &old_files), || Resolver::new(input.after, &new_files));

    let changes = changes::read(input.before, input.after, input.files, &options.cache);
    let removed = removed::removed_names(&changes);
    let needles = Needles::new(removed.keys().map(String::as_str));

    let (found, (structure, levels, uses)) = rayon::join(
        || removed::search(&needles, input.others),
        || {
            let rest = unchanged(&new_files, &changes);
            let is_whole = rest.iter().filter(|path| lang(path).is_some()).count() + changes.len() <= WHOLE_FILES;
            let marks = (!is_whole).then(|| marks(&changes, &old_resolver, &new_resolver)).flatten();
            let scan = scan(input.after, &rest, &options.cache, &needles, is_whole, marks.as_ref());
            count_in_changes(&changes, &needles, &scan.uses);
            let mut graph = Graph::new(input.after, &options.cache, &old_resolver, &new_resolver);
            graph.add_changes(&changes);
            graph.add(scan.imports);
            let importers = importers(&graph, &changes);
            let (structure, levels) = rayon::join(
                || structure(graph, &changes, scan.lines, is_whole, options.max_modules),
                || {
                    let (before, after) = (&old_resolver, &new_resolver);
                    levels(&changes, input.files, &Versions { before, after, source: input.after, importers })
                },
            );
            (structure, levels, scan.uses)
        },
    );
    let Levels { files, functions, aside } = levels;

    let (modules, links, mut points) = structure.describe(&input, &changes);
    let uses: Vec<u32> = uses.into_iter().map(AtomicU32::into_inner).collect();
    let (removed, read) = describe_removed(removed, found, &uses, &options.ignored_names);
    points.extend(read);
    points.extend(points::schema_changes(&changes));
    points.extend(points::new_dependencies(&changes, (input.before, &old_files), (input.after, &new_files)));
    points.sort_by(|a, b| b.risk.cmp(&a.risk).then_with(|| a.subject.cmp(&b.subject)));
    points.truncate(MAX_POINTS);

    let unread: BTreeSet<&str> = input
        .files
        .iter()
        .filter_map(|diff| match part(&diff.path) {
            Part::Unread(name) => Some(name),
            _ => None,
        })
        .collect();

    ArchMap {
        modules,
        links,
        removed,
        points,
        unread: unread.into_iter().map(str::to_string).collect(),
        files,
        functions,
        aside,
        took_ms: started.elapsed().as_millis() as u32,
    }
}

/// The modules of some source files of one version, and the links between them. Other files have no module.
#[tracing::instrument(skip_all, fields(files = files.len()))]
pub fn graph(source: &dyn Source, files: &[String], options: &Options) -> (Vec<Module>, Vec<Link>) {
    let resolver = Resolver::new(source, &source.files());
    let scan = scan(source, files, &options.cache, &Needles::new([]), true, None);
    let mut graph = Graph::new(source, &options.cache, &resolver, &resolver);
    graph.add(scan.imports);
    let structure = structure(graph, &[], scan.lines, true, options.max_modules);
    let input = MapInput { before: source, after: source, files: &[], others: &[] };
    let (modules, links, _) = structure.describe(&input, &[]);
    (modules, links)
}

fn describe_removed(
    names: BTreeMap<String, Anchor>,
    found: Vec<Found>,
    uses: &[u32],
    ignored: &[String],
) -> (Vec<RemovedName>, Vec<Point>) {
    let mut removed = Vec::new();
    let mut points = Vec::new();
    for (((name, anchor), found), uses) in names.into_iter().zip(found).zip(uses) {
        let common = is_common(&name, *uses);
        let ignored = ignored.contains(&name);
        if found.total > 0 && !ignored {
            points.push(Point {
                kind: PointKind::StillRead { name: name.clone(), readers: found.total },
                subject: name.clone(),
                anchor: Some(anchor.clone()),
                risk: risk(Fact::StillRead { readers: found.outside_tests, repos: found.repos, common }),
                message: None,
            });
        }
        removed.push((found.total, RemovedName { name, anchor, readers: found.readers, common, ignored }));
    }
    removed.sort_by_key(|(total, one)| (one.ignored, one.common, Reverse(*total)));
    removed.truncate(MAX_REMOVED);
    (removed.into_iter().map(|(_, one)| one).collect(), points)
}
