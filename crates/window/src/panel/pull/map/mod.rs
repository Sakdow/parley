//! The map of a pull request: the modules that it touches, the links that change, and what the user must judge.

mod canvas;
mod choose;
mod detail;
mod layout;
mod say;

pub use choose::file_of;

use super::{Load, PATIENCE};
use crate::{client::Ask as _, panel::diff::Spot, words};
use choose::{Body, module_of};
use layout::Plan;
use protocol::{ArchMap, DiffSide, MessageId, MessageState, PointKind, PullId, Query, Reply, ReviewMessage};
use std::{rc::Rc, sync::Arc};
use ui::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Version {
    Before,
    After,
    Change,
}

pub enum MapEvent {
    /// Shows a line of the diff.
    Line { path: String, line: u32 },
    /// Shows the file that a module stands for.
    Module(String),
    /// The user wants to write a message on a line.
    Write(Spot),
}

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Title(&'static str),
    /// The index of a point of the map.
    Point(usize),
    /// The index of a module that has no place in the drawing.
    Module(usize),
    Note(String),
}

pub type DrawNote = Rc<dyn Fn(&SharedString, &mut Window, &mut App) -> AnyElement>;

pub struct MapView {
    pull: PullId,
    /// The commit that the map shows.
    sha: String,
    load: Load,
    map: Arc<ArchMap>,
    plan: Arc<Plan>,
    ignored: Vec<String>,
    version: Version,
    lines: Vec<Line>,
    picked: Option<usize>,
    hovered: Option<usize>,
    list: ListState,
    draw: DrawNote,
    focus: FocusHandle,
    _plan: Task<()>,
}

impl EventEmitter<MapEvent> for MapView {}

impl MapView {
    /// `draw` gives the card of a message.
    pub fn new(pull: PullId, draw: DrawNote, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut this = Self {
                pull,
                sha: String::new(),
                load: Load::Started,
                map: Arc::default(),
                plan: Arc::default(),
                ignored: Vec::new(),
                version: Version::Change,
                lines: Vec::new(),
                picked: None,
                hovered: None,
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                draw,
                focus: cx.focus_handle(),
                _plan: Task::ready(()),
            };
            this.refresh(cx);
            this
        })
    }

    pub fn version(&self) -> Version {
        self.version
    }

    pub fn set_version(&mut self, version: Version, cx: &mut Context<Self>) {
        self.version = version;
        cx.notify();
    }

    /// Takes what changed in the replica. The panel calls it.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(pull) = cx.replica().pulls.get(&self.pull) else { return };
        let (sha, ignored) = (pull.head.sha.clone(), pull.review.ignored_names.clone());
        if self.sha != sha {
            (self.sha, self.ignored) = (sha, ignored);
            self.ask(cx);
        } else if self.ignored != ignored {
            self.ignored = ignored;
            self.place(self.map.clone(), cx);
        }
        cx.notify();
    }

    fn ask(&mut self, cx: &mut Context<Self>) {
        if self.load != Load::Ready {
            self.load = Load::Started;
        }
        let map = cx.ask(Query::PullMap { pull: self.pull.clone() });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.load == Load::Started {
                    this.load = Load::Slow;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let answer = map.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Map(map)) => this.place(Arc::new(*map), cx),
                    Ok(_) => {}
                    Err(refusal) if this.load != Load::Ready => this.load = Load::Failed(words::refusal_line(&refusal)),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn place(&mut self, map: Arc<ArchMap>, cx: &mut Context<Self>) {
        let ignored = self.ignored.clone();
        let plan = cx.background_spawn({
            let map = map.clone();
            async move { layout::plan(&map, &ignored) }
        });
        self._plan = cx.spawn(async move |this, cx| {
            let plan = plan.await;
            let _ = this.update(cx, |this, cx| {
                let picked = this.picked.and_then(|index| this.map.points.get(index)).map(|point| point.kind.clone());
                this.lines = lines(&map, &plan, &this.ignored);
                (this.map, this.plan, this.hovered) = (map, Arc::new(plan), None);
                let points =
                    || this.lines.iter().filter_map(|line| if let Line::Point(at) = line { Some(*at) } else { None });
                this.picked =
                    points().find(|at| Some(&this.map.points[*at].kind) == picked.as_ref()).or(points().next());
                this.list.reset(this.lines.len());
                this.load = Load::Ready;
                cx.notify();
            });
        });
    }

    fn pick(&mut self, point: usize, cx: &mut Context<Self>) {
        self.picked = Some(point);
        cx.notify();
    }

    fn open_module(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.emit(MapEvent::Module(id.to_string()));
    }

    /// The modules that the picked point is about.
    fn picked_nodes(&self) -> Vec<usize> {
        let Some(point) = self.picked.and_then(|at| self.map.points.get(at)) else { return Vec::new() };
        let modules: Vec<_> = match &point.kind {
            PointKind::NewLink { from, to, .. } => self
                .map
                .modules
                .iter()
                .enumerate()
                .filter(|(_, one)| one.id == *from || one.id == *to)
                .map(|(at, _)| at)
                .collect(),
            _ => point.anchor.iter().filter_map(|anchor| module_of(&self.map.modules, &anchor.path)).collect(),
        };
        let readers: Vec<_> = match &point.kind {
            PointKind::StillRead { name, .. } => {
                let removed = self.map.removed.iter().filter(|one| one.name == *name);
                removed.flat_map(|one| &one.readers).map(|reader| reader.repo.as_str()).collect()
            }
            _ => Vec::new(),
        };
        let is_picked = |body: &Body| match body {
            Body::Module(at) => modules.contains(at),
            Body::Repo(name) => readers.contains(&name.as_str()),
        };
        self.plan.nodes.iter().enumerate().filter(|(_, node)| is_picked(&node.body)).map(|(index, _)| index).collect()
    }

    /// The message of the review about a point: the one of the engine, or one on the same line.
    fn message_of<'a>(&self, point: &protocol::Point, cx: &'a App) -> Option<&'a ReviewMessage> {
        let replica = cx.replica();
        let is_shown =
            |message: &&ReviewMessage| !matches!(message.state, MessageState::Discarded | MessageState::Lost);
        let given = |id: &MessageId| replica.messages.get(id);
        point.message.as_ref().and_then(given).filter(is_shown).or_else(|| {
            let anchor = point.anchor.as_ref()?;
            let is_here = |message: &&ReviewMessage| {
                let other = &message.anchor;
                (&other.path, other.side, other.line) == (&anchor.path, anchor.side, anchor.line)
            };
            replica.messages_of(&self.pull).into_iter().filter(is_shown).find(is_here)
        })
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let stops: Vec<_> = (0..self.lines.len()).filter(|row| matches!(self.lines[*row], Line::Point(_))).collect();
        let here = stops.iter().position(|row| matches!(self.lines[*row], Line::Point(at) if Some(at) == self.picked));
        let next = match event.keystroke.key.as_str() {
            "down" => here.map_or(0, |at| at + 1),
            "up" => here.map_or(0, |at| at.saturating_sub(1)),
            "home" => 0,
            "end" => stops.len().saturating_sub(1),
            "enter" => {
                let anchor = self.picked.and_then(|at| self.map.points.get(at)?.anchor.clone());
                if let Some(anchor) = anchor {
                    cx.emit(MapEvent::Line { path: anchor.path, line: anchor.line });
                }
                return cx.stop_propagation();
            }
            _ => return,
        };
        if let Some(row) = stops.get(next.min(stops.len().saturating_sub(1)))
            && let Line::Point(at) = self.lines[*row]
        {
            self.list.scroll_to_reveal_item(*row);
            self.pick(at, cx);
        }
        cx.stop_propagation();
    }
}

/// What is under the drawing: the points, then the modules without a place, then the limits of the map.
fn lines(map: &ArchMap, plan: &Plan, ignored: &[String]) -> Vec<Line> {
    let is_shown = |kind: &PointKind| !matches!(kind, PointKind::StillRead { name, .. } if ignored.contains(name));
    let points: Vec<_> = map
        .points
        .iter()
        .enumerate()
        .filter(|(_, point)| is_shown(&point.kind))
        .map(|(at, _)| Line::Point(at))
        .collect();
    let mut lines = Vec::new();
    if !points.is_empty() {
        lines.push(Line::Title("Ce qui change entre modules"));
        lines.extend(points);
    }
    if !plan.rest.is_empty() {
        lines.push(Line::Title("Aussi dans la PR"));
        lines.extend(plan.rest.iter().copied().map(Line::Module));
    }
    let notes = [say::ignored(ignored.len()), say::unread(&map.unread)];
    lines.extend(notes.into_iter().flatten().map(Line::Note));
    lines
}

fn spot_of(anchor: &protocol::Anchor) -> Spot {
    let side = if anchor.side == DiffSide::Old { DiffSide::Old } else { DiffSide::New };
    Spot { path: anchor.path.clone().into(), side, line: anchor.line }
}

impl Focusable for MapView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MapView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.map").entered();
        self.view(window, cx)
    }
}
