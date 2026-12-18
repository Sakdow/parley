use crate::changes::{Change, line_of};
use crate::group::{folder_id, groups, labels};
use crate::links::{Graph, Order, Place, folder};
use crate::map::{DOCS, MapInput, TESTS};
use crate::part::{Part, lang, part};
use crate::resolver::unit;
use crate::risk::{Fact, risk};
use crate::source::Source;
use crate::weight::{Weight, weights_of_change};
use protocol::{Anchor, Change3, DiffSide, Link, Module, Point, PointKind};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// How many more files the map reads to know the direction of the new links.
const ORDER_FILES: usize = 1500;

/// The map after the choice of its modules.
pub struct Structure {
    weights: BTreeMap<String, Weight>,
    links: BTreeMap<(String, String), Joined>,
}

/// All the imports between two modules of the map.
#[derive(Default)]
struct Joined {
    old: Option<Place>,
    new: Option<Place>,
    against: bool,
}

#[tracing::instrument(skip_all, fields(changes = changes.len(), is_whole))]
pub fn structure(
    mut graph: Graph,
    changes: &[Change],
    lines: Vec<(String, u32)>,
    is_whole: bool,
    max_modules: usize,
) -> Structure {
    let mut weights: BTreeMap<String, Weight> = BTreeMap::new();
    let mut files: HashMap<String, Vec<String>> = HashMap::new();
    for (path, lines) in lines {
        let module = lang(&path).map_or(path.as_str(), |lang| unit(&path, lang)).to_string();
        weights.entry(module.clone()).or_default().add(&Weight::unchanged(lines));
        files.entry(module).or_default().push(path);
    }
    let mut changed = HashSet::new();
    for change in changes {
        for (module, weight) in weights_of_change(change, &graph) {
            weights.entry(module.clone()).or_default().add(&weight);
            changed.insert(module);
        }
    }

    let mut shown: BTreeSet<String> = weights.keys().cloned().collect();
    if !is_whole {
        shown = changed.clone().into_iter().collect();
        for (from, to) in graph.old.0.keys().chain(graph.new.0.keys()) {
            if changed.contains(from) || changed.contains(to) {
                shown.extend([from.clone(), to.clone()]);
            }
        }
        shown.retain(|module| weights.contains_key(module));
        graph.learn(shown.iter().filter_map(|module| files.get(module)).flatten().map(String::as_str));
        explore(&mut graph, &files);
    }

    let added = graph.added();
    let order = Order::new(&graph.old, &graph.new);
    let against: HashSet<&(String, String)> = added.par_iter().filter(|link| order.is_against(link)).collect();

    let groups = groups(&shown, &changed, max_modules);
    let mut grouped: BTreeMap<String, Weight> = BTreeMap::new();
    let closed: HashSet<&str> =
        groups.iter().filter(|(module, group)| module != group).map(|(_, group)| group.as_str()).collect();
    for (module, weight) in &weights {
        let in_folder = folder_id(folder(module));
        if let Some(group) = groups.get(module) {
            grouped.entry(group.clone()).or_default().add(weight);
        } else if closed.contains(in_folder.as_str()) {
            grouped.entry(in_folder).or_default().add(weight);
        }
    }

    let mut links: BTreeMap<(String, String), Joined> = BTreeMap::new();
    let both = graph.old.0.iter().map(|one| (one, true)).chain(graph.new.0.iter().map(|one| (one, false)));
    for ((link, place), is_old) in both {
        let (Some(from), Some(to)) = (groups.get(&link.0), groups.get(&link.1)) else { continue };
        if from == to {
            continue;
        }
        let joined = links.entry((from.clone(), to.clone())).or_default();
        let side = if is_old { &mut joined.old } else { &mut joined.new };
        if side.as_ref().is_none_or(|first| place < first) {
            *side = Some(place.clone());
        }
        joined.against |= against.contains(link);
    }
    for (id, kind) in [(TESTS, Part::Test), (DOCS, Part::Doc)] {
        for change in changes.iter().filter(|change| change.part == kind) {
            grouped.entry(id.into()).or_default().add(&Weight::of_change(change, |read| part(&read.path) == kind));
        }
    }
    Structure { weights: grouped, links }
}

/// Follows the links from the targets of the new links. A way back to their source shows the usual direction.
fn explore(graph: &mut Graph, files: &HashMap<String, Vec<String>>) {
    let mut seen: HashSet<String> = HashSet::new();
    let mut next: Vec<String> = graph.added().into_iter().map(|(_, to)| to).collect();
    let mut left = ORDER_FILES;
    while !next.is_empty() && left > 0 {
        next.retain(|module| seen.insert(module.clone()));
        let paths: Vec<&str> =
            next.iter().filter_map(|module| files.get(module)).flatten().map(String::as_str).take(left).collect();
        left -= graph.learn(paths).min(left);
        let step: HashSet<&str> = next.iter().map(String::as_str).collect();
        let targets = graph.new.0.keys().filter(|(from, _)| step.contains(from.as_str()));
        next = targets.map(|(_, to)| to.clone()).filter(|to| !seen.contains(to)).collect();
    }
}

impl Structure {
    /// The modules, the links and one point for each new link.
    pub fn describe(&self, input: &MapInput, changes: &[Change]) -> (Vec<Module>, Vec<Link>, Vec<Point>) {
        let labels = labels(self.weights.keys().map(String::as_str));
        let label = |id: &str| labels.get(id).map_or(id, String::as_str).trim_start_matches('@').to_string();
        let modules: Vec<Module> = self.weights.iter().map(|(id, weight)| weight.describe(id, label(id))).collect();
        let is_new = |id: &str| self.weights.get(id).is_some_and(|weight| weight.change() == Change3::Added);

        let mut links = Vec::with_capacity(self.links.len());
        let mut points = Vec::new();
        for ((from, to), joined) in &self.links {
            let (change, line) = match (&joined.old, &joined.new) {
                (None, Some(place)) => (Change3::Added, Some(anchor(input.after, changes, DiffSide::New, place))),
                (Some(place), None) => (Change3::Removed, Some(anchor(input.before, changes, DiffSide::Old, place))),
                _ => (Change3::Same, None),
            };
            if change == Change3::Added {
                let against = joined.against;
                points.push(Point {
                    kind: PointKind::NewLink { from: from.clone(), to: to.clone(), against },
                    subject: format!("{} → {}", label(from), label(to)),
                    anchor: line.clone(),
                    risk: risk(Fact::Link { against, new_module: is_new(from) || is_new(to) }),
                    message: None,
                });
            }
            links.push(Link { from: from.clone(), to: to.clone(), change, line });
        }
        (modules, links, points)
    }
}

fn anchor(source: &dyn Source, changes: &[Change], side: DiffSide, place: &Place) -> Anchor {
    match changes.iter().find(|change| change.diff.path == place.path) {
        Some(change) => change.anchor(side, place.line),
        None => {
            let text = source.read(&place.path).map(|text| line_of(&text, place.line).to_string()).unwrap_or_default();
            Anchor { path: place.path.clone(), side, line: place.line, text }
        }
    }
}
