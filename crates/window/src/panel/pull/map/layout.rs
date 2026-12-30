//! The place of each part: what reads at the left, what it reads at the right, the tests above or below their code.

use protocol::{Change3, MapLevel, MapPart, PartKind};
use std::{
    collections::{HashMap, HashSet},
    ops::RangeInclusive,
    sync::Arc,
};
use ui::prelude::MapShape;

const WIDTH: f32 = 200.;
const HEIGHT: f32 = 52.;
/// From a column to the next one.
const PITCH: f32 = 290.;
/// More room before the other repositories, for the words on their lines.
const OUTSIDE: f32 = 56.;
/// Between two parts of a column. A small drawing has more air.
const GAP: RangeInclusive<f32> = 30.0..=83.0;
/// Between a test and its code.
const TEST_GAP: f32 = 62.;
/// The parts of one column fill this height before the space between them gets smaller.
const FILLED: f32 = 480.;
/// Around a line that goes through a column.
const PASS_GAP: f32 = 20.;
const MOST_COLUMNS: usize = 8;
const ROUNDS: usize = 12;
/// A line with a smaller step becomes flat.
const ALMOST_FLAT: f32 = 9.;
/// A part that is nearer to the row of a neighbor goes on this row, if it has the room.
const ALMOST_ALIGNED: f32 = 24.;

/// A line from what reads to what it reads. The arrow is at the last point.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub from: usize,
    pub to: usize,
    pub points: Arc<[(f32, f32)]>,
    pub shape: MapShape,
}

/// The parts and the lines have the places of the parts and of the links of the level.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub parts: Vec<(f32, f32)>,
    /// `None` for a link whose end has no place.
    pub lines: Vec<Option<Line>>,
}

/// A link in the direction of the drawing.
#[derive(Clone, Copy)]
struct Arrow {
    left: usize,
    right: usize,
}

/// What takes a place in the columns: the parts first, then the points where a long line goes through a column. A test
/// that stands with its code has no place of its own.
struct Grid {
    columns: Vec<Vec<usize>>,
    parts: usize,
    /// The tests above and below each part.
    around: Vec<(Vec<usize>, Vec<usize>)>,
    /// Pairs of items in two columns that touch, in the order of the lines.
    steps: Vec<(usize, usize)>,
    /// The items of each line, from left to right.
    chains: Vec<Vec<usize>>,
    before: Vec<Vec<usize>>,
    after: Vec<Vec<usize>>,
}

pub fn plan(level: &MapLevel) -> Plan {
    let parts = &level.parts;
    if parts.is_empty() {
        return Plan::default();
    }
    let index: HashMap<&str, usize> = parts.iter().enumerate().map(|(at, one)| (one.id.as_str(), at)).collect();
    let ends = |from: &str, to: &str| Some((*index.get(from)?, *index.get(to)?)).filter(|(from, to)| from != to);
    let links: Vec<_> = level.links.iter().map(|link| (ends(&link.from, &link.to), link.change)).collect();
    let is_test = |at: usize| parts[at].kind == PartKind::Test;
    let tests: Vec<Vec<usize>> = (0..parts.len())
        .map(|at| {
            let read = links.iter().filter_map(|(ends, _)| *ends).filter(|(from, to)| *from == at && !is_test(*to));
            if is_test(at) { read.map(|(_, to)| to).collect() } else { Vec::new() }
        })
        .collect();
    let is_free = |at: usize| tests[at].is_empty();
    let inner: Vec<_> = links
        .iter()
        .filter_map(|(ends, change)| Some((ends.as_ref()?, change)))
        .filter(|((from, to), _)| is_free(*from) && is_free(*to))
        .map(|((from, to), change)| (*from, *to, *change))
        .collect();
    let arrows = arrows(parts, &inner);
    let layers = layers(parts, &arrows, is_free);
    let hosts: Vec<Option<usize>> = (0..parts.len()).map(|test| host(parts, test, &tests[test], &layers)).collect();
    let mut grid = Grid::new(&layers, &hosts, &arrows);
    grid.order();
    grid.stand(&hosts);
    let centers = grid.centers();
    let outside = (0..parts.len()).find(|at| parts[*at].kind == PartKind::Repo).map(|at| layers[at]);
    let x = |layer: usize| layer as f32 * PITCH + if outside == Some(layer) { OUTSIDE } else { 0. };
    let column = |at: usize| layers[hosts[at].unwrap_or(at)];
    let places: Vec<_> = (0..parts.len()).map(|at| (x(column(at)), centers[at] - HEIGHT / 2.)).collect();
    let mut routes = arrows.iter().enumerate();
    let lines = links.iter().map(|(ends, _)| {
        let (from, to) = (*ends)?;
        let route = (is_free(from) && is_free(to)).then(|| routes.next()).flatten();
        let (points, shape) = match route {
            Some((at, arrow)) if grid.chains[at].len() > 2 => {
                (grid.route(at, *arrow, arrow.left != from, &layers, &centers, x), MapShape::Across)
            }
            _ => direct(&places, from, to),
        };
        Some(Line { from, to, points: points.into(), shape })
    });
    Plan { lines: lines.collect(), parts: places }
}

/// The part that a test stands with: the one with its name, near it if several have this name, then the first one of
/// the drawing.
fn host(parts: &[MapPart], test: usize, read: &[usize], layers: &[usize]) -> Option<usize> {
    let stem = |part: &MapPart| {
        let name = part.path.rsplit('/').next().unwrap_or(&part.path).to_lowercase();
        let name = name.trim_start_matches("test_").split('.').next().unwrap_or_default().to_string();
        name.trim_end_matches("_test").to_string()
    };
    let folder = |part: &MapPart| part.path.rsplit_once('/').map(|(folder, _)| folder.to_string());
    let (name, place) = (stem(&parts[test]), folder(&parts[test]));
    read.iter().copied().min_by_key(|at| (stem(&parts[*at]) != name, folder(&parts[*at]) != place, layers[*at], *at))
}

/// Two parts that a straight line can join, or a curve between their sides.
fn direct(places: &[(f32, f32)], from: usize, to: usize) -> (Vec<(f32, f32)>, MapShape) {
    let ((ax, ay), (bx, by)) = (places[from], places[to]);
    if (ax - bx).abs() > 1. {
        let goes_right = ax < bx;
        let start = (if goes_right { ax + WIDTH } else { ax }, ay + HEIGHT / 2.);
        let end = (if goes_right { bx } else { bx + WIDTH }, by + HEIGHT / 2.);
        return (level_out(vec![start, end]), MapShape::Across);
    }
    let is_between = |(x, y): &(f32, f32)| (x - ax).abs() < 1. && *y > ay.min(by) && *y < ay.max(by);
    if places.iter().any(is_between) {
        return (vec![(ax + WIDTH, ay + HEIGHT / 2.), (bx + WIDTH, by + HEIGHT / 2.)], MapShape::Around);
    }
    let middle = ax + WIDTH / 2.;
    let ends = if ay < by { [(middle, ay + HEIGHT), (middle, by)] } else { [(middle, ay), (middle, by + HEIGHT)] };
    (ends.to_vec(), MapShape::Down)
}

/// A line between two parts that are almost on the same row.
fn level_out(mut points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    if let [start, end] = points.as_mut_slice()
        && (start.1 - end.1).abs() < ALMOST_FLAT
    {
        let middle = f32::midpoint(start.1, end.1).round();
        (start.1, end.1) = (middle, middle);
    }
    points
}

/// Gives a direction to each link so that no circle stays. The links that were there decide first. A repository that
/// reads a removed name goes to the right of the code that had it.
fn arrows(parts: &[MapPart], links: &[(usize, usize, Change3)]) -> Vec<Arrow> {
    let mut order: Vec<usize> = (0..links.len()).collect();
    order.sort_by_key(|at| links[*at].2 == Change3::Added);
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); parts.len()];
    let mut arrows = vec![Arrow { left: 0, right: 0 }; links.len()];
    for at in order {
        let (from, to, _) = links[at];
        let is_turned = parts[from].kind == PartKind::Repo || reaches(&after, to, from);
        let (left, right) = if is_turned { (to, from) } else { (from, to) };
        after[left].push(right);
        arrows[at] = Arrow { left, right };
    }
    arrows
}

fn reaches(after: &[Vec<usize>], from: usize, to: usize) -> bool {
    let mut seen = vec![false; after.len()];
    let mut next = vec![from];
    while let Some(part) = next.pop() {
        if part == to {
            return true;
        }
        if !std::mem::replace(&mut seen[part], true) {
            next.extend(&after[part]);
        }
    }
    false
}

/// The column of each part. The other repositories have the last one for them.
fn layers(parts: &[MapPart], arrows: &[Arrow], is_free: impl Fn(usize) -> bool) -> Vec<usize> {
    let is_repo = |at: usize| parts[at].kind == PartKind::Repo;
    let mut layers = vec![0_usize; parts.len()];
    let inner: Vec<_> = arrows.iter().filter(|arrow| !is_repo(arrow.right)).collect();
    for _ in 0..parts.len() {
        for arrow in &inner {
            layers[arrow.right] = layers[arrow.right].max(layers[arrow.left] + 1);
        }
    }
    // What nothing reads stands just before what it reads, so its lines stay short.
    for at in 0..parts.len() {
        if inner.iter().all(|arrow| arrow.right != at) {
            let nearest = inner.iter().filter(|arrow| arrow.left == at).map(|arrow| layers[arrow.right]).min();
            layers[at] = nearest.map_or(0, |layer| layer.saturating_sub(1));
        }
    }
    let deepest = layers.iter().copied().max().unwrap_or_default();
    if deepest >= MOST_COLUMNS {
        layers.iter_mut().for_each(|layer| *layer = *layer * (MOST_COLUMNS - 1) / deepest);
    }
    let is_linked = |at: usize| arrows.iter().any(|arrow| arrow.left == at || arrow.right == at);
    let (linked, alone): (Vec<_>, Vec<_>) =
        (0..parts.len()).filter(|at| !is_repo(*at) && is_free(*at)).partition(|at| is_linked(*at));
    let wide = (alone.len() as f32 / 2.).sqrt().ceil() as usize;
    let mut sizes = vec![0; (deepest + 1).min(MOST_COLUMNS).max(wide)];
    linked.iter().for_each(|at| sizes[layers[*at]] += 1);
    for at in alone {
        let shortest = (0..sizes.len()).min_by_key(|column| sizes[*column]).unwrap_or_default();
        layers[at] = shortest;
        sizes[shortest] += 1;
    }
    (0..parts.len()).filter(|at| is_repo(*at)).for_each(|at| layers[at] = sizes.len());
    layers
}

impl Grid {
    fn new(layers: &[usize], hosts: &[Option<usize>], arrows: &[Arrow]) -> Self {
        let count = layers.iter().copied().max().unwrap_or_default() + 1;
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); count];
        for (part, layer) in layers.iter().enumerate().filter(|(part, _)| hosts[*part].is_none()) {
            columns[*layer].push(part);
        }
        let mut items = layers.len();
        let mut chains = Vec::with_capacity(arrows.len());
        for arrow in arrows {
            let mut chain = vec![arrow.left];
            for column in columns.iter_mut().take(layers[arrow.right]).skip(layers[arrow.left] + 1) {
                column.push(items);
                chain.push(items);
                items += 1;
            }
            chain.push(arrow.right);
            chains.push(chain);
        }
        let mut grid = Self {
            columns,
            parts: layers.len(),
            around: vec![Default::default(); layers.len()],
            steps: Vec::new(),
            chains,
            before: vec![Vec::new(); items],
            after: vec![Vec::new(); items],
        };
        let is_in_column = |chain: &&Vec<usize>| chain.len() == 2 && layers[chain[0]] == layers[chain[1]];
        for pair in grid.chains.iter().filter(|chain| !is_in_column(chain)).flat_map(|chain| chain.windows(2)) {
            grid.steps.push((pair[0], pair[1]));
            grid.after[pair[0]].push(pair[1]);
            grid.before[pair[1]].push(pair[0]);
        }
        grid
    }

    fn places(&self) -> Vec<usize> {
        let mut places = vec![0; self.before.len()];
        for column in &self.columns {
            column.iter().enumerate().for_each(|(place, item)| places[*item] = place);
        }
        places
    }

    fn crossings(&self) -> usize {
        let places = self.places();
        let mut column_of = vec![0; self.before.len()];
        for (at, column) in self.columns.iter().enumerate() {
            column.iter().for_each(|item| column_of[*item] = at);
        }
        let mut count = 0;
        for (index, (left, right)) in self.steps.iter().enumerate() {
            let crosses = |(other_left, other_right): &&(usize, usize)| {
                column_of[*other_left] == column_of[*left]
                    && (places[*left] as isize - places[*other_left] as isize)
                        * (places[*right] as isize - places[*other_right] as isize)
                        < 0
            };
            count += self.steps[index + 1..].iter().filter(crosses).count();
        }
        count
    }

    /// Moves each item near the middle of its neighbors, from left to right then back, and keeps the best order.
    fn order(&mut self) {
        let mut best = (self.crossings(), self.columns.clone());
        for round in 0..ROUNDS {
            let goes_right = round % 2 == 0;
            for step in 0..self.columns.len() {
                let column = if goes_right { step } else { self.columns.len() - 1 - step };
                let places = self.places();
                let near = if goes_right { &self.before } else { &self.after };
                let middle = |item: usize| match near[item].as_slice() {
                    [] => places[item] as f32,
                    near => near.iter().map(|other| places[*other] as f32).sum::<f32>() / near.len() as f32,
                };
                let mut sorted: Vec<_> = self.columns[column].iter().map(|item| (middle(*item), *item)).collect();
                sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
                self.columns[column] = sorted.into_iter().map(|(_, item)| item).collect();
            }
            let crossings = self.crossings();
            if crossings < best.0 {
                best = (crossings, self.columns.clone());
            }
        }
        self.columns = best.1;
    }

    /// The tests of the first part of a column go above it, and those of the others below them. The next test of the
    /// same part goes to the other side.
    fn stand(&mut self, hosts: &[Option<usize>]) {
        let firsts: Vec<_> =
            self.columns.iter().filter_map(|column| column.iter().find(|item| **item < self.parts).copied()).collect();
        for (test, host) in hosts.iter().enumerate() {
            let Some(host) = *host else { continue };
            let (above, below) = &mut self.around[host];
            let starts_above = firsts.contains(&host);
            let goes_above = if above.len() == below.len() { starts_above } else { above.len() < below.len() };
            if goes_above { above.push(test) } else { below.push(test) }
        }
    }

    /// The height above and below the middle of an item, with its tests.
    fn extent(&self, item: usize) -> (f32, f32) {
        match self.around.get(item) {
            None => (0., 0.),
            Some((above, below)) => {
                let side = |tests: &Vec<usize>| HEIGHT / 2. + tests.len() as f32 * (HEIGHT + TEST_GAP);
                (side(above), side(below))
            }
        }
    }

    /// The middle of each item. The lines become as flat as the space between the items permits.
    fn centers(&self) -> Vec<f32> {
        let is_part = |item: &&usize| **item < self.parts;
        let most = self.columns.iter().map(|column| column.iter().filter(is_part).count()).max().unwrap_or_default();
        let air = (FILLED - most as f32 * HEIGHT) / most.saturating_sub(1).max(1) as f32;
        let air = air.clamp(*GAP.start(), *GAP.end());
        let gap = |a: usize, b: usize| if a.max(b) < self.parts { air } else { PASS_GAP };
        let offsets: Vec<Vec<f32>> = self
            .columns
            .iter()
            .map(|column| {
                let mut offset = 0.;
                let mut offsets = Vec::with_capacity(column.len());
                for (at, item) in column.iter().enumerate() {
                    if at > 0 {
                        let above = column[at - 1];
                        offset += self.extent(above).1 + self.extent(*item).0 + gap(above, *item);
                    }
                    offsets.push(offset);
                }
                offsets
            })
            .collect();
        let mut centers = vec![0.; self.before.len()];
        for (column, offsets) in self.columns.iter().zip(&offsets) {
            column.iter().zip(offsets).for_each(|(item, offset)| centers[*item] = *offset);
        }
        for round in 0..ROUNDS {
            for step in 0..self.columns.len() {
                let at = if round % 2 == 0 { step } else { self.columns.len() - 1 - step };
                let wanted = self.columns[at].iter().zip(&offsets[at]).map(|(item, offset)| {
                    let near = self.before[*item].iter().chain(&self.after[*item]);
                    let (sum, count) = near.fold((0., 0.), |(sum, count), other| (sum + centers[*other], count + 1.));
                    let weight = if *item < self.parts { 1. } else { 4. };
                    let (center, weight) = if count == 0. { (centers[*item], 0.01) } else { (sum / count, weight) };
                    (center - offset, weight)
                });
                let settled = settle(wanted);
                for ((item, offset), start) in self.columns[at].iter().zip(&offsets[at]).zip(settled) {
                    centers[*item] = start + offset;
                }
            }
        }
        self.close_up(&offsets, &mut centers);
        self.align(&offsets, &mut centers);
        let top = self.top(&centers);
        self.columns.iter().flatten().for_each(|item| centers[*item] = (centers[*item] - top).round());
        for (host, (above, below)) in self.around.iter().enumerate() {
            let away = |place: usize| (place + 1) as f32 * (HEIGHT + TEST_GAP);
            above.iter().enumerate().for_each(|(place, test)| centers[*test] = centers[host] - away(place));
            below.iter().enumerate().for_each(|(place, test)| centers[*test] = centers[host] + away(place));
        }
        centers
    }

    fn top(&self, centers: &[f32]) -> f32 {
        let shown = self.columns.iter().flatten();
        shown.map(|item| centers[*item] - self.extent(*item).0).fold(f32::MAX, f32::min)
    }

    /// The first item of the group of each item. Lines join the items of a group.
    fn groups(&self) -> Vec<usize> {
        fn first(groups: &[usize], mut at: usize) -> usize {
            while groups[at] != at {
                at = groups[at];
            }
            at
        }
        let mut groups: Vec<usize> = (0..self.before.len()).collect();
        for pair in self.chains.iter().flat_map(|chain| chain.windows(2)) {
            let (a, b) = (first(&groups, pair[0]), first(&groups, pair[1]));
            groups[a.max(b)] = a.min(b);
        }
        (0..groups.len()).map(|at| first(&groups, at)).collect()
    }

    /// No line says where a group is beside the others, so each group goes up as far as it can.
    fn close_up(&self, offsets: &[Vec<f32>], centers: &mut [f32]) {
        let groups = self.groups();
        let top = self.top(centers);
        let mut order: Vec<(f32, usize)> =
            self.columns.iter().flatten().map(|item| (centers[*item] - self.extent(*item).0, groups[*item])).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut seen = HashSet::new();
        for (_, group) in order.into_iter().filter(|(_, group)| seen.insert(*group)) {
            let mut free = f32::MAX;
            for (column, offsets) in self.columns.iter().zip(offsets) {
                let mut above = None;
                for (at, item) in column.iter().enumerate() {
                    if groups[*item] != group {
                        above = Some(at);
                        continue;
                    }
                    let least = match above {
                        None => top + self.extent(*item).0,
                        Some(above) => centers[column[above]] + offsets[at] - offsets[above],
                    };
                    free = free.min(centers[*item] - least);
                }
            }
            let moved = self.columns.iter().flatten().filter(|item| groups[**item] == group);
            moved.for_each(|item| centers[*item] -= free.max(0.));
        }
    }

    fn align(&self, offsets: &[Vec<f32>], centers: &mut [f32]) {
        let right = 0..self.columns.len();
        let sweeps = right.clone().map(|at| (at, &self.before)).chain(right.clone().rev().map(|at| (at, &self.after)));
        for (at, neighbors) in sweeps.chain(right.map(|at| (at, &self.before))) {
            let (column, offsets) = (&self.columns[at], &offsets[at]);
            let down = 0..column.len();
            for at in down.clone().chain(down.rev()) {
                let here = centers[column[at]];
                let near = neighbors[column[at]].iter().map(|other| centers[*other]);
                let near = near.filter(|center| (center - here).abs() < ALMOST_ALIGNED);
                let Some(wanted) = near.min_by(|a, b| (a - here).abs().total_cmp(&(b - here).abs())) else { continue };
                let above = at.checked_sub(1).map(|above| centers[column[above]] + offsets[at] - offsets[above]);
                let below = column.get(at + 1).map(|below| centers[*below] - (offsets[at + 1] - offsets[at]));
                if above.is_none_or(|least| wanted >= least - 0.5) && below.is_none_or(|most| wanted <= most + 0.5) {
                    centers[column[at]] = wanted;
                }
            }
        }
    }

    /// A long line goes between the parts of the columns that it crosses.
    fn route(
        &self,
        at: usize,
        arrow: Arrow,
        is_turned: bool,
        layers: &[usize],
        centers: &[f32],
        x: impl Fn(usize) -> f32,
    ) -> Vec<(f32, f32)> {
        let chain = &self.chains[at];
        let mut points = vec![(x(layers[arrow.left]) + WIDTH, centers[arrow.left])];
        for (step, pass) in chain[1..chain.len() - 1].iter().enumerate() {
            let start = x(layers[arrow.left] + 1 + step);
            points.extend([(start, centers[*pass]), (start + WIDTH, centers[*pass])]);
        }
        points.push((x(layers[arrow.right]), centers[arrow.right]));
        if is_turned {
            points.reverse();
        }
        points
    }
}

/// The values that never go down and stay the nearest to those that are wanted.
fn settle(wanted: impl Iterator<Item = (f32, f32)>) -> Vec<f32> {
    let mut blocks: Vec<(f32, f32, usize)> = Vec::new();
    for (value, weight) in wanted {
        let mut block = (value, weight, 1);
        while let Some((before, heavy, count)) = blocks.last().copied().filter(|(before, ..)| *before > block.0) {
            let total = heavy + block.1;
            block = ((before * heavy + block.0 * block.1) / total, total, count + block.2);
            blocks.pop();
        }
        blocks.push(block);
    }
    blocks.into_iter().flat_map(|(value, _, count)| std::iter::repeat_n(value, count)).collect()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use Change3::{Added, Changed, Same};
    use protocol::Link;
    use std::prelude::v1::test;

    pub fn part(id: &str) -> MapPart {
        MapPart {
            id: id.into(),
            name: id.into(),
            path: id.into(),
            kind: PartKind::Code,
            change: Changed,
            added: 1,
            removed: 0,
            files: 1,
            at: None,
            before: None,
            after: None,
            spot: None,
            about: String::new(),
        }
    }

    pub fn link(from: &str, to: &str, change: Change3) -> Link {
        Link { from: from.into(), to: to.into(), change, line: None }
    }

    pub fn level(parts: &[&str], links: Vec<Link>) -> MapLevel {
        MapLevel { parts: parts.iter().map(|id| part(id)).collect(), links, more: 0 }
    }

    fn place(level: &MapLevel, plan: &Plan, id: &str) -> (f32, f32) {
        plan.parts[level.parts.iter().position(|part| part.id == id).expect("the part is in the level")]
    }

    fn assert_apart(plan: &Plan) {
        for (index, a) in plan.parts.iter().enumerate() {
            for b in &plan.parts[index + 1..] {
                assert!((a.0 - b.0).abs() >= WIDTH || (a.1 - b.1).abs() >= HEIGHT, "{a:?} is on {b:?}");
            }
            assert!(a.0 >= 0. && a.1 >= 0., "{a:?}");
        }
    }

    #[test]
    fn what_reads_is_at_the_left() {
        let level = level(&["cli", "query", "store"], vec![link("cli", "query", Same), link("query", "store", Added)]);
        let plan = plan(&level);
        let x = |id| place(&level, &plan, id).0;
        assert!(x("cli") < x("query") && x("query") < x("store"));
        assert_apart(&plan);
        let line = plan.lines[0].as_ref().expect("both ends have a place");
        assert_eq!((line.shape, line.from, line.to), (MapShape::Across, 0, 1));
        assert_eq!(*line.points, [(200., 26.), (290., 26.)]);
    }

    #[test]
    fn a_new_link_that_closes_a_circle_goes_back() {
        let level = level(&["a", "b"], vec![link("b", "a", Added), link("a", "b", Same)]);
        let plan = plan(&level);
        assert!(place(&level, &plan, "a").0 < place(&level, &plan, "b").0, "the link that was there decides");
        let back = plan.lines[0].as_ref().expect("both ends have a place");
        assert!(back.points[0].0 > back.points[1].0);
    }

    #[test]
    fn a_long_line_goes_around_the_parts() {
        let links = vec![link("a", "b", Same), link("b", "c", Same), link("a", "c", Same)];
        let level = level(&["a", "b", "c"], links);
        let plan = plan(&level);
        let long = plan.lines[2].as_ref().expect("both ends have a place");
        let middle = place(&level, &plan, "b").1;
        assert_eq!(long.points.len(), 4);
        assert!(long.points[1].1 < middle || long.points[1].1 > middle + HEIGHT);
    }

    #[test]
    fn a_test_stands_with_the_code_of_its_name() {
        let mut level = level(
            &["src/cli.ts", "src/query.ts", "tests/query.test.ts"],
            vec![
                link("src/cli.ts", "src/query.ts", Same),
                link("tests/query.test.ts", "src/cli.ts", Same),
                link("tests/query.test.ts", "src/query.ts", Same),
            ],
        );
        level.parts[2].kind = PartKind::Test;
        let plan = plan(&level);
        assert_apart(&plan);
        let (code, test) = (plan.parts[1], plan.parts[2]);
        assert_eq!((test.0, test.1 + HEIGHT + TEST_GAP), code, "it is above the first part of the column");
        let shapes: Vec<_> = plan.lines.iter().flatten().map(|line| line.shape).collect();
        assert_eq!(shapes, [MapShape::Across, MapShape::Across, MapShape::Down]);
    }

    #[test]
    fn a_line_goes_around_a_part_that_is_in_its_way() {
        let places = [(0., 0.), (0., 100.), (0., 200.)];
        assert_eq!(direct(&places, 0, 1), (vec![(100., 52.), (100., 100.)], MapShape::Down));
        assert_eq!(direct(&places, 1, 0), (vec![(100., 100.), (100., 52.)], MapShape::Down));
        assert_eq!(direct(&places, 0, 2).1, MapShape::Around);
    }

    #[test]
    fn another_repository_is_at_the_right_of_the_code_that_it_reads() {
        let mut level = level(&["query", "store", "repo:web"], vec![link("query", "store", Same)]);
        level.links.push(link("repo:web", "query", Same));
        level.parts[2].kind = PartKind::Repo;
        let plan = plan(&level);
        let x = |id| place(&level, &plan, id).0;
        assert!(x("repo:web") > x("store"));
        assert_apart(&plan);
    }

    #[test]
    fn two_groups_stay_near_each_other() {
        let links = [("ask", "search"), ("ask", "show"), ("search", "merge"), ("ingest", "page"), ("page", "split")];
        let more = [("page", "title"), ("page", "insert"), ("insert", "sql")];
        let links = links.iter().chain(&more).map(|(from, to)| link(from, to, Same)).collect();
        let names = ["ask", "search", "show", "merge", "ingest", "page", "split", "title", "insert", "sql"];
        let level = level(&names, links);
        let plan = plan(&level);
        assert_apart(&plan);
        let lowest = plan.parts.iter().map(|(_, y)| *y).fold(0., f32::max);
        assert!(lowest <= 4. * (HEIGHT + GAP.end()), "{:?}", plan.parts);
    }

    #[test]
    fn parts_of_a_chain_are_on_one_row() {
        let links = vec![
            link("cli", "ingest", Same),
            link("cli", "query", Same),
            link("ingest", "split", Same),
            link("ingest", "store", Same),
            link("query", "split", Added),
            link("query", "store", Added),
        ];
        let mut level = level(&["cli", "ingest", "query", "split", "store", "repo:web"], links);
        level.links.push(link("repo:web", "store", Same));
        level.parts[5].kind = PartKind::Repo;
        let plan = plan(&level);
        let y = |id| place(&level, &plan, id).1;
        assert_eq!((y("ingest"), y("query"), y("store")), (y("split"), y("store"), y("repo:web")));
    }

    #[test]
    fn a_level_with_many_parts_keeps_them_apart() {
        let names: Vec<_> = (0..40).map(|n| format!("src/m{n:03}.ts")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let links = (0..120).map(|n| {
            let change = if n % 40 == 0 { Added } else { Same };
            link(names[(n * 7) % 40], names[(n * 13 + n / 5 + 1) % 40], change)
        });
        let plan = plan(&level(&names, links.collect()));
        assert_apart(&plan);
        assert!(plan.parts.iter().all(|(x, _)| *x <= (MOST_COLUMNS - 1) as f32 * PITCH));
    }

    #[test]
    fn parts_without_a_link_share_the_columns() {
        let plan = plan(&level(&["a", "b", "c", "d", "e", "f", "g", "h", "i"], Vec::new()));
        assert_apart(&plan);
        assert_eq!(plan.parts.iter().filter(|(x, _)| *x == 0.).count(), 3);
    }

    #[test]
    fn settled_values_never_go_down() {
        assert_eq!(settle([(1., 1.), (5., 1.), (3., 1.), (9., 1.)].into_iter()), [1., 4., 4., 9.]);
    }
}
