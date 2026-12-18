//! The drawing of the modules and of their links.

use super::{
    MapView, Version,
    choose::{Body, Kind},
    layout::{Edge, HEIGHT, Node, WIDTH},
};
use crate::{panel::pull::lines, words};
use gpui_kit::accesskit::Role;
use gpui_kit::{Background, Bounds, PathBuilder, Pixels, Point, canvas, fill, point, size as area};
use protocol::{Change3, Module};
use ui::prelude::*;

const DOTS: f32 = 16.;
/// The height that the words under the drawing take.
const LEGEND: f32 = 24.;
/// The width of the bar for the module with the most lines.
const BAR: f32 = 64.;

impl MapView {
    pub(super) fn drawing(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let plan = self.plan.clone();
        let picked = self.picked_nodes();
        let shown = plan.edges.iter().enumerate().filter(|(_, edge)| self.shows_edge(edge));
        let mut looks: Vec<_> = shown.map(|(index, edge)| (index, self.look(edge, &picked, cx))).collect();
        looks.sort_by_key(|(_, look)| look.rank);
        let paths = canvas(|_, _, _| (), {
            let plan = plan.clone();
            move |bounds, _, window, _| {
                for (index, look) in &looks {
                    paint(&plan.edges[*index].points, look, bounds.origin, window);
                }
            }
        });
        let title = |x: f32, text: &'static str| {
            div().absolute().left(px(x)).top(px(14.)).type_small().text_color(c.text_faint).bg(c.pane).child(text)
        };
        let largest = self.map.modules.iter().map(|one| one.added + one.removed).max().unwrap_or(1).max(1);
        let nodes: Vec<_> = plan
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| self.shows_node(node))
            .map(|(index, node)| self.node(index, node, picked.contains(&index), largest, window, cx))
            .collect();
        let board = div()
            .relative()
            .flex_none()
            .w(px(plan.width))
            .h(px(plan.height))
            .child(paths.absolute().size_full())
            .when(plan.last.is_some(), |el| el.child(title(24., "Importe")))
            .children(plan.last.map(|x| title(x, "Est importé")))
            .children(plan.outside.filter(|_| self.version == Version::Change).map(|x| title(x, "Dehors")))
            .children(nodes);
        div()
            .relative()
            .size_full()
            .child(
                canvas(|_, _, _| (), move |bounds, _, window, _| paint_dots(bounds, c.line_strong, window))
                    .absolute()
                    .size_full(),
            )
            .child(div().id("map-board").test_support().size_full().overflow_scroll().child(
                div().min_w_full().min_h_full().flex().items_center().justify_center().pb(px(LEGEND)).child(board),
            ))
            .children(self.legend(cx))
            .into_any_element()
    }

    fn shows_node(&self, node: &Node) -> bool {
        match (&node.body, self.version) {
            (Body::Repo(_), version) => version == Version::Change,
            (Body::Module(_), Version::Change) => true,
            (Body::Module(at), Version::Before) => self.map.modules[*at].change != Change3::Added,
            (Body::Module(at), Version::After) => self.map.modules[*at].change != Change3::Removed,
        }
    }

    fn shows_edge(&self, edge: &Edge) -> bool {
        match self.version {
            Version::Change => true,
            Version::Before => matches!(edge.kind, Kind::Same | Kind::Removed),
            Version::After => matches!(edge.kind, Kind::Same | Kind::Added),
        }
    }

    fn look(&self, edge: &Edge, picked: &[usize], cx: &App) -> Look {
        let c = cx.colors();
        let is_near = self.hovered.is_some_and(|node| edge.from == node || edge.to == node);
        let is_picked = picked.contains(&edge.from) && picked.contains(&edge.to);
        let plain = if is_near { c.text_soft } else { c.text_faint.opacity(0.55) };
        let width = if is_near || is_picked { 2.25 } else { 1.5 };
        match edge.kind {
            kind if kind == Kind::Same || self.version != Version::Change => {
                Look { rank: is_near.into(), color: plain, width: 1., dashed: false }
            }
            Kind::Removed => Look { rank: 2, color: c.removed, width, dashed: true },
            Kind::Added => Look { rank: 3, color: c.link, width, dashed: false },
            _ => Look { rank: 4, color: c.signal, width, dashed: true },
        }
    }

    fn node(
        &self,
        index: usize,
        node: &Node,
        picked: bool,
        largest: u32,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = *cx.colors();
        let hover = cx.listener(move |this, on: &bool, _, cx| {
            this.hovered = if *on { Some(index) } else { this.hovered.filter(|other| *other != index) };
            cx.notify();
        });
        let card = div()
            .id(("module", index))
            .test_support()
            .absolute()
            .left(px(node.x))
            .top(px(node.y))
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .col()
            .justify_center()
            .gap(px(2.))
            .px(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(if picked { c.text } else { c.line_strong })
            .bg(c.raised)
            .on_hover(hover);
        match &node.body {
            Body::Repo(name) => card
                .aria_label(format!("Repo {name}"))
                .child(div().type_code().truncate().child(name.clone()))
                .child(div().type_small().text_color(c.text_faint).child("repo"))
                .into_any_element(),
            Body::Module(at) => {
                let Some(module) = self.map.modules.get(*at) else { return div().into_any_element() };
                let is_touched = module.change != Change3::Same;
                let id = module.id.clone();
                card.when(is_touched, |el| {
                    el.role(Role::Button)
                        .aria_label(format!("{}, {}", module.label, about(module, self.version)))
                        .tab_index(0)
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.hover))
                        .focus_visible(move |s| s.border_color(c.link))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_module(&id, cx)))
                })
                .tooltip(tip(module.id.clone()))
                .child(
                    div()
                        .type_code()
                        .truncate()
                        .when(!is_touched, |el| el.text_color(c.text_soft))
                        .child(module.label.clone()),
                )
                .child(match self.version {
                    Version::Change if is_touched => changed(module, largest, cx),
                    version => div().type_small().text_color(c.text_faint).truncate().child(about(module, version)),
                })
                .into_any_element()
            }
        }
    }

    /// Says what the lines mean, for those that are in the drawing.
    fn legend(&self, cx: &App) -> Option<Div> {
        let c = *cx.colors();
        let has = |kind: Kind| self.version == Version::Change && self.plan.edges.iter().any(|edge| edge.kind == kind);
        let kinds = [
            (Kind::Added, c.link, "Lien ajouté"),
            (Kind::Removed, c.removed, "Lien supprimé"),
            (Kind::StillRead, c.signal, "Nom supprimé, encore lu"),
        ];
        let kinds: Vec<_> = kinds.into_iter().filter(|(kind, ..)| has(*kind)).collect();
        let sample = |(kind, color, name): (Kind, Hsla, &'static str)| {
            let dash = || div().h(px(2.)).bg(color);
            let mark = match kind {
                Kind::Added => div().row().child(dash().w(px(16.))),
                _ => div().row().gap(px(2.)).children((0..3).map(|_| dash().w(px(4.)))),
            };
            div().row().gap(px(6.)).child(mark).child(name)
        };
        (!kinds.is_empty()).then(|| {
            div()
                .absolute()
                .left(px(12.))
                .bottom(px(8.))
                .row()
                .gap(px(14.))
                .px(px(6.))
                .rounded(px(size::RADIUS_SMALL))
                .bg(c.pane)
                .type_small()
                .text_color(c.text_soft)
                .children(kinds.into_iter().map(sample))
        })
    }
}

struct Look {
    /// The lines that matter are above the others.
    rank: u8,
    color: Hsla,
    width: f32,
    dashed: bool,
}

fn about(module: &Module, version: Version) -> String {
    let lines = |lines: u32| words::count(lines as usize, "ligne");
    let files = || words::count(module.files as usize, "fichier");
    match version {
        _ if module.files > 1 => files(),
        Version::Before => lines(module.lines_before),
        Version::After => lines(module.lines_after),
        Version::Change => match module.change {
            Change3::Same => lines(module.lines_after),
            Change3::Added => format!("nouveau, {}", lines(module.lines_after)),
            Change3::Removed => format!("supprimé, {}", lines(module.lines_before)),
            Change3::Changed => format!("{} ajoutées, {} supprimées", lines(module.added), lines(module.removed)),
        },
    }
}

/// `+258 −41` and a bar, so the eye finds the largest change first.
fn changed(module: &Module, largest: u32, cx: &App) -> Div {
    let c = cx.colors();
    let part = |count: u32| (BAR * count as f32 / largest as f32).max(if count > 0 { 1.5 } else { 0. });
    let mark = match module.change {
        Change3::Added => Some("nouveau"),
        Change3::Removed => Some("supprimé"),
        _ => None,
    };
    let bar = |count: u32, color: Hsla| div().h(px(4.)).w(px(part(count))).rounded(px(1.)).bg(color);
    div().row().gap(px(6.)).overflow_hidden().child(lines(module.added, module.removed, cx)).child(match mark {
        Some(mark) => div().type_small().text_color(c.text_faint).child(mark),
        None => div().row().gap(px(1.)).child(bar(module.added, c.added)).child(bar(module.removed, c.removed)),
    })
}

fn paint_dots(bounds: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let count = |length: Pixels| (f32::from(length) / DOTS).round() as usize;
    for row in 0..count(bounds.size.height) {
        for column in 0..count(bounds.size.width) {
            let at = bounds.origin + point(px(column as f32 * DOTS + 7.5), px(row as f32 * DOTS + 7.5));
            window.paint_quad(fill(Bounds::new(at, area(px(1.5), px(1.5))), color));
        }
    }
}

/// The line, then its arrow. Each part leaves a module flat and arrives flat.
fn paint(points: &[(f32, f32)], look: &Look, origin: Point<Pixels>, window: &mut Window) {
    const HEAD: f32 = 6.;
    let (Some(start), [.., before, end]) = (points.first(), points) else { return };
    let at = |x: f32, y: f32| origin + point(px(x), px(y));
    let is_loop = before.0 == end.0;
    let way = if end.0 > before.0 { 1. } else { -1. };
    let mut line = PathBuilder::stroke(px(look.width));
    if look.dashed {
        line = line.dash_array(&[px(5.), px(4.)]);
    }
    line.move_to(at(start.0, start.1));
    for (index, pair) in points.windows(2).enumerate() {
        let ((ax, ay), (mut bx, by)) = (pair[0], pair[1]);
        if index + 2 == points.len() {
            bx -= way * HEAD * 0.7;
        }
        if is_loop {
            line.cubic_bezier_to(at(bx, by), at(ax + 40., ay), at(bx + 40., by));
        } else if ay == by {
            line.line_to(at(bx, by));
        } else {
            let middle = (ax + bx) / 2.;
            line.cubic_bezier_to(at(bx, by), at(middle, ay), at(middle, by));
        }
    }
    if let Ok(path) = line.build() {
        window.paint_path(path, Background::from(look.color));
    }
    let mut head = PathBuilder::fill();
    let half = if look.width > 1. { 3.5 } else { 3. };
    head.move_to(at(end.0, end.1));
    head.line_to(at(end.0 - way * HEAD, end.1 - half));
    head.line_to(at(end.0 - way * HEAD, end.1 + half));
    head.close();
    if let Ok(path) = head.build() {
        window.paint_path(path, Background::from(look.color));
    }
}
