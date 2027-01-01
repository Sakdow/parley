//! The surface of the map: its parts, their lines and the marks on them.

use super::{Level, MapEvent, MapView, Pick, Version, layout::Line, light::Light, say};
use crate::panel::pull::Load;
use protocol::{Change3, Link, MapDepth, MapPart, PartKind};
use ui::prelude::*;

impl MapView {
    pub(super) fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match &self.load {
            Load::Started => return map_surface("Map", false, cx).into_any_element(),
            Load::Slow => {
                return map_surface("Map", false, cx).child(loads("Building the map…", cx)).into_any_element();
            }
            Load::Failed(reason) => {
                let again = Button::new("map-again", "Retry")
                    .before(Icon::Refresh)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.ask(cx)));
                let failed = Empty::new(Icon::Warning, "The map did not load", reason.clone()).child(again);
                return map_surface("Map", false, cx).child(failed).into_any_element();
            }
            Load::Ready => {}
        }
        let levels = self.levels.clone();
        if levels.iter().all(|level| level.level.parts.is_empty()) && self.changes().is_empty() {
            return self.off(cx);
        }
        if self.sight.is_moving(cx) || self.walk(cx).is_some() {
            window.request_animation_frame();
        }
        let this = cx.weak_entity();
        let size = map_size(move |bounds, _, cx| {
            let _ = this.update(cx, |this, cx| {
                if this.sight.measure(bounds) {
                    // The size comes after the drawing of the page, so the parts show in the next one.
                    let this = cx.weak_entity();
                    cx.defer(move |cx| drop(this.update(cx, |this, cx| this.aim(false, cx))));
                }
            });
        });
        let held = self.sight.drag.is_some();
        let level = levels.iter().find(|level| level.depth == self.depth);
        let drawing = match (level, self.sight.now(cx)) {
            (Some(level), Some(camera)) => self.drawing(level, camera, cx),
            _ => Vec::new(),
        };
        let nothing = level.is_none_or(|level| level.level.parts.is_empty());
        let nothing = nothing.then(|| map_says(say::nothing(self.depth, &self.map.unread), None, cx));
        map_surface("Map of the pull request", held, cx)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::close))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::wheel))
            .child(size)
            .children(drawing)
            .children(nothing)
            .child(self.tools(window, cx))
            .child(self.foot(cx))
            .children(self.card(cx))
            .into_any_element()
    }

    /// A page without a drawing, with the button that opens what changed.
    fn off(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_one = self.pull(cx).is_some_and(|pull| pull.files == 1);
        let see = self.map.aside.first().map(|file| {
            let path = file.path.clone();
            let open = cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(MapEvent::File(path.clone())));
            Button::new("map-see", if is_one { "See the file" } else { "See the files" }).on_click(open)
        });
        map_off(say::off(is_one), see.map(IntoElement::into_any_element), cx).into_any_element()
    }

    fn drawing(&self, level: &Level, camera: MapCamera, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let light = self.light(cx);
        let shown: Vec<bool> = level.level.parts.iter().map(|part| self.shows(part)).collect();
        let is_shown = |line: &&Line| [line.from, line.to].iter().all(|at| shown.get(*at) == Some(&true));
        let links = level.level.links.iter().zip(&level.plan.lines).enumerate();
        let lines = links.filter_map(|(at, (link, line))| {
            let line = line.as_ref().filter(is_shown)?;
            let is_here = match self.version {
                Version::Changes => true,
                Version::Before => link.change != Change3::Added,
                Version::After => link.change != Change3::Removed,
            };
            let (ink, word) = self.ink(link, &level.level.parts[line.from]);
            is_here.then(|| MapLine {
                points: line.points.clone(),
                shape: line.shape,
                ink,
                is_lit: light.has_link(at),
                word: word.map(Into::into),
            })
        });
        let lines: Vec<_> = lines.collect();
        let walk = self.walk(cx).zip(self.way()).map(|(walk, way)| {
            let calls = way.path.calls().map(|(from, to)| {
                let at = level.level.links.iter().position(|link| link.from == from && link.to == to)?;
                let line = level.plan.lines.get(at)?.as_ref().filter(is_shown)?;
                let points = line.points.clone();
                Some(MapLine { points, shape: line.shape, ink: MapInk::Walk, is_lit: true, word: None })
            });
            map_walk(camera, walk, &calls.collect::<Vec<_>>(), cx).into_any_element()
        });
        let lines = map_lines(camera, lines, cx).into_any_element();
        let parts = level.level.parts.iter().enumerate().filter(|(at, _)| shown[*at]);
        let nodes = parts.clone().map(|(at, part)| self.node(level, at, part, &light, camera, cx));
        let nodes: Vec<_> = nodes.collect();
        let marks = parts.filter_map(|(at, part)| self.mark(at, part, level.plan.parts[at], &light, camera, cx));
        std::iter::once(lines).chain(walk).chain(nodes).chain(marks).collect()
    }

    /// The look of a link, and the word on it. The code before and after has no change to show.
    fn ink(&self, link: &Link, from: &MapPart) -> (MapInk, Option<&'static str>) {
        if self.way().is_some_and(|way| way.path.takes(&link.from, &link.to)) {
            return (MapInk::Walk, None);
        }
        match (self.version, from.kind, link.change) {
            (Version::Before | Version::After, ..) => (MapInk::Plain, None),
            (_, PartKind::Repo, _) => (MapInk::Removed, Some("still read")),
            (_, _, Change3::Same) => (MapInk::Plain, None),
            (_, _, Change3::Changed) => (MapInk::Changed, None),
            (_, _, Change3::Added) => (MapInk::New, None),
            (_, _, Change3::Removed) => (MapInk::Removed, Some("removed")),
        }
    }

    fn node(
        &self,
        level: &Level,
        at: usize,
        part: &MapPart,
        light: &Light,
        camera: MapCamera,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = part.id.clone();
        let has_changes = self.version == Version::Changes;
        let is_picked = match &self.pick {
            Pick::Part(picked) => *picked == part.id,
            Pick::Way(way) => way.path.steps.get(way.step).is_some_and(|step| step.part == part.id),
            Pick::Nothing | Pick::Change(_) => false,
        };
        let is_function = level.depth == MapDepth::Functions;
        MapNode::new(("map-part", at), part.name.clone(), level.plan.parts[at], camera)
            .under(say::under(part, level.depth))
            .when_some(part.at.as_ref().filter(|_| is_function), |node, at| node.line(at.line))
            .when(has_changes && !is_function, |node| node.counts(part.added, part.removed))
            .fresh(has_changes && part.change == Change3::Added)
            .same(!part.is_changed())
            .outside(part.kind == PartKind::Repo)
            .picked(is_picked)
            .muted(!light.has_part(at))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.focus.focus(window, cx);
                this.toggle_part(&id, cx);
            }))
            .on_hover({
                let this = cx.weak_entity();
                move |over, _, cx| drop(this.update(cx, |this, cx| this.hover(at, over, cx)))
            })
            .into_any_element()
    }

    fn hover(&mut self, at: usize, over: bool, cx: &mut Context<Self>) {
        let next = if over { Some(at) } else { self.hovered.filter(|hovered| *hovered != at) };
        if self.sight.drag.is_none() && std::mem::replace(&mut self.hovered, next) != next {
            cx.notify();
        }
    }

    /// The steps of the way on a part, or its comments.
    fn mark(
        &self,
        at: usize,
        part: &MapPart,
        place: (f32, f32),
        light: &Light,
        camera: MapCamera,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let is_muted = !light.has_part(at);
        if let Some(way) = self.way() {
            let numbers = way.path.numbers(&part.id);
            let is_lit = self.walk(cx).is_some_and(|walk| numbers.iter().any(|number| walk.lights(number - 1)));
            let steps: Vec<_> = numbers.iter().map(usize::to_string).collect();
            let badge = MapBadge::steps(steps.join(", "), place, camera).muted(is_muted).lit(is_lit);
            return (!steps.is_empty()).then(|| badge.into_any_element());
        }
        let comments = self.comments.on.get(&part.id).filter(|_| self.version == Version::Changes)?;
        let waits = comments.iter().filter(|held| held.waits).count();
        let first = comments.iter().find(|held| held.waits).or(comments.first())?.id.clone();
        let name = format!("{} on {}", crate::words::count(comments.len(), "comment"), part.name);
        let follow = cx.listener(move |this, _: &ClickEvent, window, cx| this.follow(&first, window, cx));
        let count = if waits > 0 { waits } else { comments.len() };
        let badge = MapBadge::comments(count, waits > 0, place, camera).muted(is_muted);
        Some(badge.on_click(("map-comments", at), name, follow).into_any_element())
    }
}
