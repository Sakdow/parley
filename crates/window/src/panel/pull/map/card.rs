//! The card at the right of the map: the changes, the part that the user picked, or the way to a comment.

use super::{Held, MapEvent, MapView, Pick, Version, Way, say, spot_of};
use crate::{
    client::Ask as _,
    go::{Attach, Go, Target, go},
    panel::pull::kind::{kind_mark, kind_name, place},
    words,
};
use protocol::{Anchor, Attachment, Command, MapDepth, MapPart, PartKind, PointKind, Reader, RepoId, ReviewMessage};
use ui::prelude::*;

/// The readers of one name that the card shows.
const MOST_READERS: usize = 12;

impl MapView {
    pub(super) fn card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (name, content) = match &self.pick {
            Pick::Way(way) => ("The way to the comment", self.way_card(way, cx)?),
            Pick::Part(_) => ("The part", self.part_card(cx)?),
            Pick::Nothing | Pick::Change(_) => {
                let changes = self.changes();
                if changes.is_empty() || self.version != Version::Changes {
                    return None;
                }
                let is_small = self.sight.page(self.low).is_some_and(|page| page.width < MAP_WIDE);
                if is_small && !self.is_unfolded {
                    let open = cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.is_unfolded = true;
                        cx.notify();
                    });
                    let button = Button::new("map-unfold", words::count(changes.len(), "change")).on_click(open);
                    return Some(map_folded(button, cx).into_any_element());
                }
                ("What changes between the parts", self.changes_card(&changes, is_small, cx))
            }
        };
        Some(map_card("map-card", name, self.low.max(14.), content, cx).into_any_element())
    }

    fn changes_card(&self, changes: &[usize], can_fold: bool, cx: &mut Context<Self>) -> AnyElement {
        let fold = can_fold.then(|| {
            Button::icon("map-fold", Icon::Close, "Fold the list")
                .small()
                .quiet()
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    (this.is_unfolded, this.pick) = (false, Pick::Nothing);
                    cx.notify();
                }))
                .into_any_element()
        });
        let title = format!("{} between the parts", words::count(changes.len(), "change"));
        let rows: Vec<_> = changes.iter().filter_map(|at| self.change(*at, cx)).collect();
        map_changes(title, fold, rows, cx).into_any_element()
    }

    fn change(&self, at: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let point = self.map.points.get(at)?;
        let message = self.message_of(point, cx).cloned();
        let ink = match point.kind {
            PointKind::NewLink { .. } | PointKind::NewDependency { .. } => MapInk::New,
            PointKind::StillRead { .. } => MapInk::Removed,
            PointKind::Schema => MapInk::Changed,
        };
        let is_open = matches!(self.pick, Pick::Change(open) if open == at);
        let row = MapChange::new(("point", at), ink, say::title(point))
            .detail(say::state(&self.map, point, message.as_ref()))
            .open(is_open)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.focus.focus(window, cx);
                this.pick_change(at, cx);
            }));
        if !is_open {
            return Some(row.into_any_element());
        }
        let removed = match &point.kind {
            PointKind::StillRead { name, .. } => self.map.removed.iter().find(|one| one.name == *name),
            _ => None,
        };
        let readers: Vec<_> = removed.map_or(&[][..], |one| &one.readers).iter().collect();
        let code = point.anchor.as_ref().map(|anchor| map_code(&self.code_of(anchor), cx).into_any_element());
        let link = point.anchor.as_ref().map(|anchor| {
            let (path, line) = (anchor.path.clone(), anchor.line);
            let open = cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.emit(MapEvent::Line { path: path.clone(), line });
            });
            map_place("map-line", place(anchor), open, cx).into_any_element()
        });
        let comment = message.as_ref().map(|message| self.comment(message, 0, cx));
        let mut actions = Vec::new();
        if message.is_none() {
            actions.extend(self.write(point.anchor.as_ref(), cx));
        }
        actions.extend(removed.map(|one| {
            let (pull, name) = (self.pull.clone(), one.name.clone());
            Button::new("ignore-name", "Ignore name")
                .quiet()
                .small()
                .tip("Hides this name from the map for this PR")
                .on_click(move |_, _, cx| cx.command(Command::IgnoreName { pull: pull.clone(), name: name.clone() }))
                .into_any_element()
        }));
        let actions = (!actions.is_empty()).then(|| map_zoom(actions).into_any_element());
        let row = row.children(code).children(link).children(self.readers(&readers, cx));
        Some(row.children(comment).children(actions).into_any_element())
    }

    /// The lines of the other repositories that read a name.
    fn readers(&self, readers: &[&Reader], cx: &App) -> Vec<AnyElement> {
        let row = |(index, reader): (usize, &&Reader)| {
            let repo = cx.replica().repos.values().find(|repo| repo.name == reader.repo).map(|repo| repo.id.clone());
            let place = format!("{} · {}:{}", reader.repo, words::file_name(&reader.path), reader.line);
            let row = MapReader::new(("reader", index), place, reader.text.trim().to_string());
            let target = repo.map(|repo| Target::File { repo, path: reader.path.clone(), line: Some(reader.line) });
            row.when_some(target, |row, target| row.on_click(go(target))).into_any_element()
        };
        readers.iter().take(MOST_READERS).enumerate().map(row).collect()
    }

    /// The user can write on a line that the diff has. On their own pull request, there is nobody to write to.
    fn write(&self, anchor: Option<&Anchor>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let spot = anchor.map(spot_of).filter(|_| self.pull(cx).is_some_and(|pull| !pull.mine))?;
        let write = cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(MapEvent::Write(spot.clone())));
        Some(Button::new("map-write", "Comment").small().quiet().on_click(write).into_any_element())
    }

    fn comment(&self, message: &ReviewMessage, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let id = message.id.clone();
        let waits = self.comments.on.values().flatten().any(|held| held.id == id && held.waits);
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
            if this.comments.ways.contains(&id) {
                this.follow(&id, window, cx);
            } else {
                cx.emit(MapEvent::Comment(id.clone()));
            }
        });
        MapComment::new(("map-comment", index), kind_mark(message.kind, cx), message.title.clone(), waits, open)
            .into_any_element()
    }

    fn close_button(&self, name: &'static str, cx: &mut Context<Self>) -> Button {
        Button::icon("map-close", Icon::Close, name)
            .small()
            .quiet()
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.unpick(cx)))
    }

    fn part_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (_, part) = self.picked_part()?;
        let level = self.level()?;
        let held = self.comments.on.get(&part.id).map(|held| held.as_slice()).unwrap_or_default();
        let messages: Vec<_> =
            held.iter().filter_map(|Held { id, .. }| cx.replica().messages.get(id)).cloned().collect();
        let comments: Vec<_> =
            messages.iter().enumerate().map(|(index, message)| self.comment(message, index, cx)).collect();
        let (readers, read) = level.level.neighbors(&part.id);
        let mut links = Vec::new();
        for (label, parts) in [("Read by", readers), ("Reads", read)] {
            let start = links.len() * 100;
            let names = parts.into_iter().filter(|part| self.shows(part)).enumerate().map(|(index, part)| {
                let id = part.id.clone();
                let pick = cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_part(&id, cx));
                text_link(("map-link", start + index), part.name.clone(), None, cx).on_click(pick).into_any_element()
            });
            let names: Vec<_> = names.collect();
            links.extend((!names.is_empty()).then(|| map_reads(label, names, cx).into_any_element()));
        }
        let close = self.close_button("Close", cx);
        if part.kind == PartKind::Repo {
            let is_here = |reader: &&Reader| reader.repo == part.name;
            let names = self.map.removed.iter().filter(|one| !self.ignored.contains(&one.name));
            let readers: Vec<_> = names.flat_map(|one| &one.readers).filter(is_here).collect();
            let title = map_title(part.name.clone(), "Another repo", "It still reads what this PR removes.", close, cx);
            let readers = map_group(self.readers(&readers, cx)).into_any_element();
            return Some(map_picked(part.id.clone().into(), [title.into_any_element(), readers], cx));
        }
        let place = part.at.as_ref().map_or_else(|| part.path.clone(), |at| format!("{}:{}", at.path, at.line));
        let title = map_title(part.name.clone(), place, part.about.clone(), close, cx).into_any_element();
        let groups = [comments, links].into_iter().filter(|group| !group.is_empty());
        let groups: Vec<_> = groups.map(|group| map_group(group).into_any_element()).collect();
        let actions = map_actions(self.actions(part, level.depth, cx)).into_any_element();
        Some(map_picked(part.id.clone().into(), std::iter::once(title).chain(groups).chain([actions]), cx))
    }

    fn actions(&self, part: &MapPart, depth: MapDepth, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let repo = self.pull(cx).and_then(|pull| pull.repo.clone());
        let mut actions = Vec::new();
        if part.is_changed() || repo.is_some() {
            let open = cx.listener(|this, _: &ClickEvent, window, cx| this.open_code(window, cx));
            actions.push(Button::new("map-code", "Open the code").small().on_click(open).into_any_element());
        }
        actions.extend(self.write(part.spot.as_ref(), cx));
        if let Some(repo) = repo {
            let attachment = attachment_of(part, repo);
            let ask = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                window.dispatch_action(Box::new(Attach(attachment.clone())), cx);
            };
            actions.push(Button::new("map-ask", "Ask Claude").small().quiet().on_click(ask).into_any_element());
        }
        if depth == MapDepth::Files && part.is_changed() {
            let is_read = self.pull(cx).is_some_and(|pull| pull.review.read.contains(&part.path));
            let (pull, path) = (self.pull.clone(), part.path.clone());
            let seen = Button::new("map-viewed", if is_read { "Viewed" } else { "Mark viewed" })
                .small()
                .quiet()
                .on_click(move |_, _, cx| {
                    cx.command(Command::MarkRead { pull: pull.clone(), path: path.clone(), read: !is_read });
                });
            actions.push(if is_read { seen.before(Icon::Check) } else { seen }.into_any_element());
        }
        actions
    }

    /// Opens the code of what the card is about. The diff has the changed lines, and the repository has the others.
    pub(super) fn open_code(&self, window: &mut Window, cx: &mut Context<Self>) {
        let line = |anchor: &Anchor| MapEvent::Line { path: anchor.path.clone(), line: anchor.line };
        match &self.pick {
            Pick::Nothing => {}
            Pick::Change(at) => {
                if let Some(anchor) = self.map.points.get(*at).and_then(|point| point.anchor.as_ref()) {
                    cx.emit(line(anchor));
                }
            }
            Pick::Way(way) => {
                let anchor = cx.replica().messages.get(&way.comment).map(|message| line(&message.anchor));
                if let Some(anchor) = anchor {
                    cx.emit(anchor);
                }
            }
            Pick::Part(_) => {
                let Some((_, part)) = self.picked_part() else { return };
                if let Some(spot) = &part.spot {
                    return cx.emit(line(spot));
                }
                let Some(repo) = self.pull(cx).and_then(|pull| pull.repo.clone()) else { return };
                let target = Target::File { repo, path: part.path.clone(), line: part.at.as_ref().map(|at| at.line) };
                window.dispatch_action(Box::new(Go(target)), cx);
            }
        }
    }

    fn way_card(&self, way: &Way, cx: &mut Context<Self>) -> Option<AnyElement> {
        let message = cx.replica().messages.get(&way.comment)?.clone();
        let level = &self.level()?.level;
        let ways = &self.comments.ways;
        let at = ways.iter().position(|id| *id == way.comment).unwrap_or_default();
        let go = |id: &'static str, icon: Icon, name: &'static str, back: bool, cx: &mut Context<Self>| {
            let step = cx.listener(move |this, _: &ClickEvent, window, cx| this.next_way(back, window, cx));
            Button::icon(id, icon, name).small().quiet().on_click(step).into_any_element()
        };
        let mut tools = Vec::new();
        if ways.len() > 1 {
            tools.push(go("map-previous", Icon::ChevronLeft, "Previous comment", true, cx));
            tools.push(format!("{} of {}", at + 1, ways.len()).into_any_element());
            tools.push(go("map-next", Icon::ChevronRight, "Next comment", false, cx));
        }
        tools.push(self.close_button("Close the way", cx).into_any_element());
        let steps = way.path.steps.iter().enumerate().map(|(index, step)| {
            let name = level.part(&step.part).map(|part| part.name.clone()).unwrap_or_default();
            let row = MapStep::new(("map-step", index), index + 1, name, say::step(&step.way));
            let row = if index == way.step { row.here(Some(self.code_of(&step.at))) } else { row };
            row.place(place(&step.at))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.set_step(index, cx);
                }))
                .into_any_element()
        });
        let steps: Vec<_> = steps.collect();
        let id = message.id.clone();
        let read = cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(MapEvent::Comment(id.clone())));
        let read = Button::new("map-read", "Read the comment").small().on_click(read);
        let code = cx.listener(|this, _: &ClickEvent, window, cx| this.open_code(window, cx));
        let code = Button::new("map-code", "Open the code").small().quiet().on_click(code);
        let actions = map_actions([read.into_any_element(), code.into_any_element()]).px(px(8.)).into_any_element();
        let (icon, hue) = kind_mark(message.kind, cx);
        let kind = (icon, hue, kind_name(message.kind));
        let key = SharedString::from(message.id.as_str().to_string());
        Some(map_way(key, kind, message.title.clone(), tools, steps.into_iter().chain([actions]), cx))
    }
}

/// A function goes to Claude with the line that declares it.
fn attachment_of(part: &MapPart, repo: RepoId) -> Attachment {
    match &part.at {
        Some(at) => Attachment::lines(repo, at.path.clone(), (at.line, at.line), at.text.clone()),
        None => Attachment::File { repo, path: part.path.clone() },
    }
}
