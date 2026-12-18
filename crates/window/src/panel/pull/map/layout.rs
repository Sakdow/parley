//! The place of each module: who imports at the left, what it imports at the right, few lines that cross.

use super::choose::{Body, Chosen, Kind, choose};
use protocol::ArchMap;

pub const WIDTH: f32 = 144.;
pub const HEIGHT: f32 = 54.;
/// From a column to the next one.
const PITCH: f32 = 196.;
const LEFT: f32 = 24.;
const TOP: f32 = 45.;
const END: f32 = 20.;
/// Between two modules. A small drawing has more air.
const GAP: std::ops::RangeInclusive<f32> = 26.0..=60.0;
/// The modules of one column fill this height before the space between them gets smaller.
const FILLED: f32 = 340.;
/// Around a line that goes through a column.
const PASS_GAP: f32 = 14.;
/// With more columns the drawing is too wide for the panel.
const MOST_COLUMNS: usize = 5;
const ROUNDS: usize = 12;
/// A line with a smaller step becomes flat.
const ALMOST_FLAT: f32 = 9.;

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub body: Body,
    pub x: f32,
    pub y: f32,
}

/// A line from an importer to what it imports. The arrow is at the last point.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub kind: Kind,
    pub points: Vec<(f32, f32)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub width: f32,
    pub height: f32,
    /// The left of the last column of modules, if there is more than one.
    pub last: Option<f32>,
    /// The left of the column of the other repositories.
    pub outside: Option<f32>,
    pub rest: Vec<usize>,
}

/// A link in the direction of the drawing. `turned` says that the arrow goes back to the left.
struct Arc {
    left: usize,
    right: usize,
    turned: bool,
}

/// What takes a place in the columns: the nodes first, then the points where a long line goes through a column.
struct Grid {
    columns: Vec<Vec<usize>>,
    nodes: usize,
    /// Pairs of items in two columns that touch, in the order of the lines.
    steps: Vec<(usize, usize)>,
    /// The items of each line, from left to right.
    chains: Vec<Vec<usize>>,
    before: Vec<Vec<usize>>,
    after: Vec<Vec<usize>>,
}

pub fn plan(map: &ArchMap, ignored: &[String]) -> Plan {
    let Chosen { nodes, links, rest } = choose(map, ignored);
    if nodes.is_empty() {
        return Plan { rest, ..Plan::default() };
    }
    let arcs = arcs(nodes.len(), &links);
    let (layers, count) = layers(&nodes, &arcs);
    let mut grid = Grid::new(&layers, &arcs);
    grid.order();
    let centers = grid.centers();
    let x = |layer: usize| LEFT + layer as f32 * PITCH;
    let has_outside = nodes.iter().any(|body| matches!(body, Body::Repo(_)));
    let inner = count - usize::from(has_outside);
    let edges = grid.edges(&links, &arcs, &layers, &centers, x);
    let nodes: Vec<_> = nodes
        .into_iter()
        .enumerate()
        .map(|(at, body)| Node { body, x: x(layers[at]), y: centers[at] - HEIGHT / 2. })
        .collect();
    let bottom = centers.iter().fold(0_f32, |bottom, y| bottom.max(*y)) + HEIGHT / 2.;
    Plan {
        nodes,
        edges,
        width: x(count - 1) + WIDTH + END,
        height: bottom + END,
        last: (inner > 1).then(|| x(inner - 1)),
        outside: has_outside.then(|| x(count - 1)),
        rest,
    }
}

/// Gives a direction to each link so that no circle stays. The links that were there decide first.
fn arcs(nodes: usize, links: &[(usize, usize, Kind)]) -> Vec<Arc> {
    let mut order: Vec<usize> = (0..links.len()).collect();
    order.sort_by_key(|at| links[*at].2);
    let mut after: Vec<Vec<usize>> = vec![Vec::new(); nodes];
    let mut turned = vec![false; links.len()];
    for at in order {
        let (from, to, kind) = links[at];
        turned[at] = kind == Kind::StillRead || reaches(&after, to, from);
        let (left, right) = if turned[at] { (to, from) } else { (from, to) };
        after[left].push(right);
    }
    let arc = |((from, to, _), turned): (&(usize, usize, Kind), bool)| {
        let (left, right) = if turned { (*to, *from) } else { (*from, *to) };
        Arc { left, right, turned }
    };
    links.iter().zip(turned).map(arc).collect()
}

fn reaches(after: &[Vec<usize>], from: usize, to: usize) -> bool {
    let mut seen = vec![false; after.len()];
    let mut next = vec![from];
    while let Some(node) = next.pop() {
        if node == to {
            return true;
        }
        if !std::mem::replace(&mut seen[node], true) {
            next.extend(&after[node]);
        }
    }
    false
}

/// The column of each node and the number of columns. The other repositories have the last one for them.
fn layers(nodes: &[Body], arcs: &[Arc]) -> (Vec<usize>, usize) {
    let is_repo = |node: usize| matches!(nodes[node], Body::Repo(_));
    let mut layers = vec![0; nodes.len()];
    let inner: Vec<_> = arcs.iter().filter(|arc| !is_repo(arc.right)).collect();
    for _ in 0..nodes.len() {
        for arc in &inner {
            layers[arc.right] = layers[arc.right].max(layers[arc.left] + 1);
        }
    }
    let deepest = layers.iter().copied().max().unwrap_or_default();
    if deepest >= MOST_COLUMNS {
        layers.iter_mut().for_each(|layer| *layer = *layer * (MOST_COLUMNS - 1) / deepest);
    }
    let is_alone = |node: &usize| !is_repo(*node) && !arcs.iter().any(|arc| arc.left == *node || arc.right == *node);
    let alone: Vec<_> = (0..nodes.len()).filter(is_alone).collect();
    let mut count = (deepest + 1).min(MOST_COLUMNS).max(alone.len().div_ceil(4).min(3));
    let mut sizes = vec![0; count];
    (0..nodes.len()).filter(|node| !is_repo(*node) && !alone.contains(node)).for_each(|node| sizes[layers[node]] += 1);
    for node in alone {
        let shortest = (0..count).min_by_key(|column| sizes[*column]).unwrap_or_default();
        layers[node] = shortest;
        sizes[shortest] += 1;
    }
    if (0..nodes.len()).any(is_repo) {
        (0..nodes.len()).filter(|node| is_repo(*node)).for_each(|node| layers[node] = count);
        count += 1;
    }
    (layers, count)
}

impl Grid {
    fn new(layers: &[usize], arcs: &[Arc]) -> Self {
        let count = layers.iter().copied().max().unwrap_or_default() + 1;
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); count];
        layers.iter().enumerate().for_each(|(node, layer)| columns[*layer].push(node));
        let mut items = layers.len();
        let mut chains = Vec::with_capacity(arcs.len());
        for arc in arcs {
            let mut chain = vec![arc.left];
            for column in columns.iter_mut().take(layers[arc.right]).skip(layers[arc.left] + 1) {
                column.push(items);
                chain.push(items);
                items += 1;
            }
            chain.push(arc.right);
            chains.push(chain);
        }
        let mut grid = Self {
            columns,
            nodes: layers.len(),
            steps: Vec::new(),
            chains,
            before: vec![Vec::new(); items],
            after: vec![Vec::new(); items],
        };
        let is_loop = |chain: &&Vec<usize>| chain.len() == 2 && layers[chain[0]] == layers[chain[1]];
        for pair in grid.chains.iter().filter(|chain| !is_loop(chain)).flat_map(|chain| chain.windows(2)) {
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

    fn height(&self, item: usize) -> f32 {
        if item < self.nodes { HEIGHT } else { 0. }
    }

    /// The middle of each item. The lines become as flat as the space between the items permits.
    fn centers(&self) -> Vec<f32> {
        let is_node = |item: &&usize| **item < self.nodes;
        let most = self.columns.iter().map(|column| column.iter().filter(is_node).count()).max().unwrap_or_default();
        let air = (FILLED - most as f32 * HEIGHT) / most.saturating_sub(1).max(1) as f32;
        let air = air.clamp(*GAP.start(), *GAP.end());
        let gap = |a: usize, b: usize| if a.max(b) < self.nodes { air } else { PASS_GAP };
        let offsets: Vec<Vec<f32>> = self
            .columns
            .iter()
            .map(|column| {
                let mut offset = 0.;
                let mut offsets = Vec::with_capacity(column.len());
                for (at, item) in column.iter().enumerate() {
                    if at > 0 {
                        let above = column[at - 1];
                        offset += (self.height(above) + self.height(*item)) / 2. + gap(above, *item);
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
                    let weight = if *item < self.nodes { 1. } else { 4. };
                    let (center, weight) = if count == 0. { (centers[*item], 0.01) } else { (sum / count, weight) };
                    (center - offset, weight)
                });
                let settled = settle(wanted);
                for ((item, offset), start) in self.columns[at].iter().zip(&offsets[at]).zip(settled) {
                    centers[*item] = start + offset;
                }
            }
        }
        let top = (0..centers.len()).map(|item| centers[item] - self.height(item) / 2.).fold(f32::MAX, f32::min);
        centers.iter().map(|center| (center - top + TOP).round()).collect()
    }

    fn edges(
        &self,
        links: &[(usize, usize, Kind)],
        arcs: &[Arc],
        layers: &[usize],
        centers: &[f32],
        x: impl Fn(usize) -> f32,
    ) -> Vec<Edge> {
        let leaves = self.ports(centers, |chain| (chain[0], chain[1]));
        let arrives = self.ports(centers, |chain| (chain[chain.len() - 1], chain[chain.len() - 2]));
        let edge = |(at, (from, to, kind)): (usize, &(usize, usize, Kind))| {
            let (arc, chain) = (&arcs[at], &self.chains[at]);
            let (left, right) = (x(layers[arc.left]) + WIDTH, x(layers[arc.right]));
            let is_loop = layers[arc.left] == layers[arc.right];
            let mut points = vec![(left, centers[arc.left] + leaves[at])];
            for (step, pass) in chain[1..chain.len() - 1].iter().enumerate() {
                let start = x(layers[arc.left] + 1 + step);
                points.extend([(start, centers[*pass]), (start + WIDTH, centers[*pass])]);
            }
            points.push((if is_loop { left } else { right }, centers[arc.right] + arrives[at]));
            if let [start, end] = points.as_mut_slice()
                && (start.1 - end.1).abs() < ALMOST_FLAT
            {
                let middle = ((start.1 + end.1) / 2.).round();
                (start.1, end.1) = (middle, middle);
            }
            if arc.turned {
                points.reverse();
            }
            Edge { from: *from, to: *to, kind: *kind, points }
        };
        links.iter().enumerate().map(edge).collect()
    }

    /// The distance from the middle of a node, for each line, so that two lines never share their end.
    fn ports(&self, centers: &[f32], ends: impl Fn(&[usize]) -> (usize, usize)) -> Vec<f32> {
        const STEP: f32 = 12.;
        let mut ports = vec![0.; self.chains.len()];
        for node in 0..self.nodes {
            let mut lines: Vec<(f32, usize)> = self
                .chains
                .iter()
                .enumerate()
                .filter_map(|(at, chain)| {
                    let (here, other) = ends(chain);
                    (here == node).then(|| (centers[other], at))
                })
                .collect();
            lines.sort_by(|a, b| a.0.total_cmp(&b.0));
            let last = lines.len().saturating_sub(1) as f32;
            let step = STEP.min((HEIGHT - 16.) / last.max(1.));
            for (place, (_, at)) in lines.into_iter().enumerate() {
                ports[at] = (place as f32 - last / 2.) * step;
            }
        }
        ports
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
mod tests {
    use super::super::choose::tests::{link, module};
    use super::*;
    use protocol::Change3::{Added, Same};
    use protocol::Link;
    use std::prelude::v1::test;

    fn map(modules: &[&str], links: Vec<Link>) -> ArchMap {
        ArchMap { modules: modules.iter().map(|id| module(id, 3)).collect(), links, ..Default::default() }
    }

    fn at<'a>(map: &ArchMap, plan: &'a Plan, id: &str) -> &'a Node {
        let module = map.modules.iter().position(|one| one.id == id).unwrap();
        plan.nodes.iter().find(|node| node.body == Body::Module(module)).unwrap()
    }

    fn assert_apart(plan: &Plan) {
        for (index, a) in plan.nodes.iter().enumerate() {
            for b in &plan.nodes[index + 1..] {
                assert!((a.x - b.x).abs() >= WIDTH || (a.y - b.y).abs() >= HEIGHT, "{a:?} is on {b:?}");
            }
            assert!(a.x >= 0. && a.y >= 0. && a.x + WIDTH <= plan.width && a.y + HEIGHT <= plan.height);
        }
    }

    #[test]
    fn importers_are_at_the_left() {
        let map = map(&["cli", "query", "store"], vec![link("cli", "query", Same), link("query", "store", Added)]);
        let plan = plan(&map, &[]);
        let x = |id| at(&map, &plan, id).x;
        assert!(x("cli") < x("query") && x("query") < x("store"));
        assert_apart(&plan);
        assert_eq!((plan.last, plan.outside), (Some(x("store")), None));
    }

    #[test]
    fn a_new_link_that_closes_a_circle_goes_back() {
        let map = map(&["a", "b"], vec![link("b", "a", Added), link("a", "b", Same)]);
        let plan = plan(&map, &[]);
        assert!(at(&map, &plan, "a").x < at(&map, &plan, "b").x, "the link that was there decides");
        let back = plan.edges.iter().find(|edge| edge.kind == Kind::Added).unwrap();
        assert!(back.points[0].0 > back.points.last().unwrap().0);
    }

    #[test]
    fn a_long_line_goes_around_the_modules() {
        let links = vec![link("a", "b", Same), link("b", "c", Same), link("a", "c", Same)];
        let map = map(&["a", "b", "c"], links);
        let plan = plan(&map, &[]);
        let long = plan.edges.iter().find(|edge| edge.points.len() == 4).unwrap();
        let middle = at(&map, &plan, "b");
        assert!(long.points[1].1 < middle.y || long.points[1].1 > middle.y + HEIGHT);
    }

    #[test]
    fn a_map_of_300_modules_stays_small() {
        let names: Vec<_> = (0..300).map(|n| format!("src/m{n:03}.ts")).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        let links = (0..900).map(|n| {
            let change = if n % 40 == 0 { Added } else { Same };
            link(names[(n * 7) % 300], names[(n * 13 + n / 5 + 1) % 300], change)
        });
        let map = map(&names, links.collect());
        let plan = plan(&map, &[]);
        assert_apart(&plan);
        assert!(plan.width <= LEFT + PITCH * 5., "{}", plan.width);
        assert!(plan.height < 1000., "{}", plan.height);
        assert_eq!(plan.nodes.len() + plan.rest.len(), 300);
    }

    #[test]
    fn modules_without_a_link_share_the_columns() {
        let plan = plan(&map(&["a", "b", "c", "d", "e", "f", "g", "h", "i"], Vec::new()), &[]);
        assert_apart(&plan);
        assert_eq!(plan.nodes.iter().filter(|node| node.x == LEFT).count(), 3);
    }

    #[test]
    fn settled_values_never_go_down() {
        assert_eq!(settle([(1., 1.), (5., 1.), (3., 1.), (9., 1.)].into_iter()), [1., 4., 4., 9.]);
    }
}
