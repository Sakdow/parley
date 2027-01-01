//! The map of a pull request: its modules, its files or its functions, what changes between them, and the way through
//! the code that leads to a comment.

mod card;
mod draw;
mod layout;
mod light;
mod paint;
mod say;
mod sight;
mod tools;

use super::{Load, PATIENCE, menu::OpenMenu};
use crate::{client::Ask as _, go, panel::diff::Spot, words};
use gpui_kit::component::input::{InputEvent, InputState};
use layout::Plan;
use light::{Light, Wish};
use paint::{CodeLine, colors};
use protocol::{
    Anchor, ArchMap, Change3, CodePath, MapDepth, MapLevel, MapPart, MessageId, MessagePlace, MessageState, PartKind,
    PointKind, Pull, PullId, Query, Reply, ReviewMessage,
};
use sight::{Aim, DEPTHS, Sight};
use std::{collections::HashMap, sync::Arc, time::Instant};
use ui::{Design, code::Runs, prelude::*};

/// What one step of the wheel and one click on a button multiply.
const WHEEL: f32 = 1.12;
const STEP: f32 = 1.2;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Version {
    Changes,
    Before,
    After,
}

pub enum MapEvent {
    /// Shows a line of the diff.
    Line { path: String, line: u32 },
    /// Shows a file of the diff.
    File(String),
    /// The user wants to write a message on a line.
    Write(Spot),
    /// Shows a comment in the list of the review.
    Comment(MessageId),
    /// The map of the last commit did not come, or it came.
    Late,
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Version,
    Aside,
}

/// One level with the place of its parts.
#[derive(Default)]
struct Level {
    depth: MapDepth,
    level: MapLevel,
    plan: Plan,
}

/// The way to a comment, and the step on the screen.
struct Way {
    comment: MessageId,
    path: CodePath,
    step: usize,
}

/// What the card at the right is about.
enum Pick {
    Nothing,
    /// The id of a part.
    Part(String),
    /// The index of a point of the map.
    Change(usize),
    Way(Way),
}

/// A comment of the review, on the map.
#[derive(Clone, PartialEq)]
struct Held {
    id: MessageId,
    /// The user did not choose it.
    waits: bool,
}

#[derive(Default)]
struct Comments {
    /// By the id of the part that has them.
    on: HashMap<String, Vec<Held>>,
    /// Those that a way leads to, in the order of the review.
    ways: Vec<MessageId>,
}

pub struct MapView {
    pull: PullId,
    /// The commit that the map shows.
    sha: String,
    load: Load,
    /// Why the map of the last commit did not come. The one on the screen is older.
    late: Option<String>,
    map: Arc<ArchMap>,
    levels: Arc<Vec<Level>>,
    ignored: Vec<String>,
    depth: MapDepth,
    version: Version,
    shows_same: bool,
    shows_tests: bool,
    pick: Pick,
    /// When the user asked for the way on the screen.
    walks: Option<Instant>,
    hovered: Option<usize>,
    /// On a small surface, the user opened the list of the changes.
    is_unfolded: bool,
    comments: Comments,
    /// The colors of the lines of code in the card.
    colors: HashMap<CodeLine, Runs>,
    find: Entity<InputState>,
    menu: OpenMenu<Shown>,
    sight: Sight,
    /// The height that the bar of the review covers.
    low: f32,
    focus: FocusHandle,
    _plan: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<MapEvent> for MapView {}

impl MapView {
    pub fn new(pull: PullId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
            let subscriptions = vec![cx.subscribe_in(&find, window, Self::hear_find)];
            let mut this = Self {
                pull,
                sha: String::new(),
                load: Load::Started,
                late: None,
                map: Arc::default(),
                levels: Arc::default(),
                ignored: Vec::new(),
                depth: MapDepth::default(),
                version: Version::Changes,
                shows_same: true,
                shows_tests: true,
                pick: Pick::Nothing,
                walks: None,
                hovered: None,
                is_unfolded: false,
                comments: Comments::default(),
                colors: HashMap::new(),
                find,
                menu: OpenMenu::new(cx),
                sight: Sight::default(),
                low: 0.,
                focus: cx.focus_handle(),
                _plan: Task::ready(()),
                _subscriptions: subscriptions,
            };
            this.refresh(cx);
            this
        })
    }

    /// The bar of the review is over the map, or not.
    pub fn set_bar(&mut self, has_bar: bool, cx: &mut Context<Self>) {
        let low = if has_bar { MAP_LOW } else { 14. };
        if std::mem::replace(&mut self.low, low) != low {
            self.aim(false, cx);
        }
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
        self.comments = self.count(cx);
        cx.notify();
    }

    pub fn late(&self) -> Option<&String> {
        self.late.as_ref()
    }

    pub fn ask(&mut self, cx: &mut Context<Self>) {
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
                    Ok(Reply::Map(map)) => {
                        this.late = None;
                        this.place(Arc::new(*map), cx);
                    }
                    Ok(_) => {}
                    Err(refusal) if this.load != Load::Ready => this.load = Load::Failed(words::refusal_line(&refusal)),
                    Err(refusal) => this.late = Some(words::refusal_line(&refusal)),
                }
                cx.emit(MapEvent::Late);
                cx.notify();
            });
        })
        .detach();
    }

    fn place(&mut self, map: Arc<ArchMap>, cx: &mut Context<Self>) {
        let (ignored, theme) = (self.ignored.clone(), Design::global(cx).syntax.clone());
        let work = cx.background_spawn({
            let map = map.clone();
            async move {
                let level = |(depth, _): &(MapDepth, &str)| {
                    let level = map.level(*depth, &ignored).into_owned();
                    Level { depth: *depth, plan: layout::plan(&level), level }
                };
                let lines: Vec<_> = map.points.iter().filter_map(|point| point.anchor.clone()).collect();
                (DEPTHS.iter().map(level).collect::<Vec<_>>(), colors(&lines, &theme))
            }
        });
        self._plan = cx.spawn(async move |this, cx| {
            let (levels, colors) = work.await;
            let _ = this.update(cx, |this, cx| {
                let change = match &this.pick {
                    Pick::Change(at) => this.map.points.get(*at).map(|point| point.kind.clone()),
                    _ => None,
                };
                (this.map, this.levels, this.hovered) = (map, Arc::new(levels), None);
                this.colors.extend(colors);
                this.load = Load::Ready;
                this.comments = this.count(cx);
                this.keep(change, cx);
                this.aim(false, cx);
                cx.notify();
            });
        });
    }

    /// What the user picked stays, if the new map still has it.
    fn keep(&mut self, change: Option<PointKind>, cx: &App) {
        self.pick = match std::mem::replace(&mut self.pick, Pick::Nothing) {
            Pick::Part(id) if self.level().is_some_and(|level| level.level.part(&id).is_some()) => Pick::Part(id),
            Pick::Change(_) => {
                let at = change.and_then(|kind| self.map.points.iter().position(|point| point.kind == kind));
                at.map_or(Pick::Nothing, Pick::Change)
            }
            Pick::Way(way) => {
                let anchor = cx.replica().messages.get(&way.comment).map(|message| &message.anchor);
                match anchor.and_then(|anchor| self.map.functions.path_to(anchor)) {
                    Some(path) => Pick::Way(Way { step: way.step.min(path.steps.len() - 1), path, ..way }),
                    None => Pick::Nothing,
                }
            }
            _ => Pick::Nothing,
        };
        if !matches!(self.pick, Pick::Part(_) | Pick::Way(_)) && self.sight.aim != Aim::Free {
            self.sight.aim = Aim::All;
        }
    }

    fn level(&self) -> Option<&Level> {
        self.levels.iter().find(|level| level.depth == self.depth)
    }

    fn pull<'a>(&self, cx: &'a App) -> Option<&'a Pull> {
        cx.replica().pulls.get(&self.pull)
    }

    /// The comments of the review that can still leave, or that left.
    fn messages<'a>(&self, cx: &'a App) -> Vec<&'a ReviewMessage> {
        let mut messages = cx.replica().messages_by_weight(&self.pull);
        messages.retain(|message| !matches!(message.state, MessageState::Discarded | MessageState::Lost));
        messages
    }

    fn count(&self, cx: &App) -> Comments {
        let Some(level) = self.level() else { return Comments::default() };
        let replica = cx.replica();
        let held = |message: &ReviewMessage| {
            let waits = matches!(replica.place_of(message), MessagePlace::Unread | MessagePlace::TakenBack);
            Held { id: message.id.clone(), waits }
        };
        let messages = self.messages(cx);
        let ways = messages.iter().filter(|message| self.map.functions.path_to(&message.anchor).is_some());
        let ways = ways.map(|message| message.id.clone()).collect();
        let on = self.map.comments_on(&level.level, level.depth, messages);
        let on = on.into_iter().map(|(id, list)| (id, list.into_iter().map(held).collect()));
        Comments { on: on.collect(), ways }
    }

    /// The message of the review about a change: the one of the engine, or one on the same line.
    fn message_of<'a>(&self, point: &protocol::Point, cx: &'a App) -> Option<&'a ReviewMessage> {
        let messages = self.messages(cx);
        let given = point.message.as_ref().and_then(|id| messages.iter().find(|message| message.id == *id));
        let here = || {
            let anchor = point.anchor.as_ref()?;
            messages.iter().find(|message| {
                let other = &message.anchor;
                (&other.path, other.side, other.line) == (&anchor.path, anchor.side, anchor.line)
            })
        };
        given.or_else(here).copied()
    }

    /// The changes that the user did not ignore.
    fn changes(&self) -> Vec<usize> {
        let is_shown = |kind: &PointKind| match kind {
            PointKind::StillRead { name, .. } => !self.ignored.contains(name),
            _ => true,
        };
        let points = self.map.points.iter().enumerate();
        points.filter(|(_, point)| is_shown(&point.kind)).map(|(at, _)| at).collect()
    }

    fn way(&self) -> Option<&Way> {
        match &self.pick {
            Pick::Way(way) => Some(way),
            _ => None,
        }
    }

    fn picked_part(&self) -> Option<(usize, &MapPart)> {
        let Pick::Part(id) = &self.pick else { return None };
        self.level()?.level.parts.iter().enumerate().find(|(_, part)| part.id == *id)
    }

    /// The part is in this version of the code, and the user did not hide its kind.
    fn shows(&self, part: &MapPart) -> bool {
        if self.way().is_some_and(|way| way.path.steps.iter().any(|step| step.part == part.id)) {
            return true;
        }
        let is_here = !matches!(
            (self.version, part.kind, part.change),
            (Version::Before | Version::After, PartKind::Repo, _)
                | (Version::Before, _, Change3::Added)
                | (Version::After, _, Change3::Removed)
        );
        let is_hidden = match part.kind {
            PartKind::Test => !self.shows_tests,
            PartKind::Repo => false,
            PartKind::Code => !self.shows_same && !part.is_changed(),
        };
        is_here && !is_hidden
    }

    fn light(&self, cx: &App) -> Light {
        let Some(level) = self.level() else { return Light::default() };
        let text = self.find.read(cx).value();
        let change = match &self.pick {
            Pick::Change(at) => self.map.points.get(*at),
            _ => None,
        };
        let wish = Wish {
            way: self.way(),
            text: text.trim(),
            change: change.map(|point| self.map.touched(&level.level, level.depth, point)),
            near: self.picked_part().map(|(at, _)| at).or(self.hovered),
        };
        Light::of(&level.level, &wish)
    }

    /// Puts the drawing where the aim says.
    fn aim(&mut self, slowly: bool, cx: &mut Context<Self>) {
        let (Some(level), Some(page)) = (self.level(), self.sight.page(self.low)) else { return };
        let all = || {
            let shown = level.level.parts.iter().zip(&level.plan.parts).filter(|(part, _)| self.shows(part));
            shown.map(|(_, place)| *place).collect::<Vec<_>>()
        };
        let camera = match &self.sight.aim {
            Aim::Free => None,
            Aim::All => MapCamera::fit(&all(), page, false),
            Aim::Parts(parts) => {
                let places: Vec<_> = parts.iter().filter_map(|at| level.plan.parts.get(*at).copied()).collect();
                let step = self.way().and_then(|way| way.path.steps.get(way.step));
                let step = self.places_of(step.map(|step| step.part.as_str())).first().map(|at| level.plan.parts[*at]);
                let camera = MapCamera::fit(&places, page, true);
                camera.map(|camera| step.and_then(|step| camera.reached(&[step], page)).unwrap_or(camera))
            }
        };
        if let Some(camera) = camera {
            self.sight.go(camera, slowly, cx);
        }
        cx.notify();
    }

    fn fit(&mut self, cx: &mut Context<Self>) {
        self.sight.aim = match self.way() {
            Some(way) => Aim::Parts(self.places_of(way.path.steps.iter().map(|step| step.part.as_str()))),
            None => Aim::All,
        };
        self.aim(true, cx);
    }

    fn places_of<'a>(&self, ids: impl IntoIterator<Item = &'a str>) -> Vec<usize> {
        let Some(level) = self.level() else { return Vec::new() };
        let place = |id: &str| level.level.parts.iter().position(|part| part.id == id);
        ids.into_iter().filter_map(place).collect()
    }

    /// Moves only if the part is not on the screen with its neighbors. The part comes alone if they have no room, or
    /// for a step of a way.
    fn bring(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(level) = self.level() else { return };
        let mut ids = vec![id];
        if self.way().is_none() {
            let (readers, read) = level.level.neighbors(id);
            ids.extend(readers.into_iter().chain(read).filter(|part| self.shows(part)).map(|part| part.id.as_str()));
        }
        let places: Vec<_> = self.places_of(ids).iter().map(|at| level.plan.parts[*at]).collect();
        let (Some(camera), Some(page)) = (self.sight.now(cx), self.sight.page(self.low)) else { return };
        if camera.shows(&places, page) {
            return;
        }
        let alone = || camera.reached(&places[..places.len().min(1)], page);
        if let Some(camera) = camera.reached(&places, page).or_else(alone) {
            self.sight.aim = Aim::Free;
            self.sight.go(camera, true, cx);
        }
    }

    fn set_depth(&mut self, depth: MapDepth, cx: &mut Context<Self>) {
        (self.depth, self.hovered, self.pick) = (depth, None, Pick::Nothing);
        self.comments = self.count(cx);
        self.sight.aim = Aim::All;
        self.aim(true, cx);
    }

    fn set_version(&mut self, version: Version, cx: &mut Context<Self>) {
        self.version = version;
        if !matches!(self.pick, Pick::Part(_)) {
            self.pick = Pick::Nothing;
        }
        cx.notify();
    }

    fn pick_part(&mut self, id: &str, cx: &mut Context<Self>) {
        self.pick = Pick::Part(id.to_string());
        self.bring(id, cx);
        cx.notify();
    }

    /// A second click on a part leaves it.
    fn toggle_part(&mut self, id: &str, cx: &mut Context<Self>) {
        match &self.pick {
            Pick::Part(picked) if picked == id => self.unpick(cx),
            _ => self.pick_part(id, cx),
        }
    }

    fn unpick(&mut self, cx: &mut Context<Self>) {
        self.pick = Pick::Nothing;
        cx.notify();
    }

    fn pick_change(&mut self, change: usize, cx: &mut Context<Self>) {
        self.pick = match self.pick {
            Pick::Change(open) if open == change => Pick::Nothing,
            _ => Pick::Change(change),
        };
        cx.notify();
    }

    /// Shows the way that leads to a comment. A comment outside the functions shows its part.
    fn follow(&mut self, comment: &MessageId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = cx.replica().messages.get(comment).map(|message| message.anchor.clone()) else { return };
        self.clear_find(window, cx);
        self.version = Version::Changes;
        self.focus.focus(window, cx);
        match self.map.functions.path_to(&anchor) {
            Some(path) => {
                self.paint_code(path.steps.iter().map(|step| step.at.clone()).collect(), cx);
                (self.depth, self.hovered) = (MapDepth::Functions, None);
                self.pick = Pick::Way(Way { comment: comment.clone(), step: path.here, path });
                self.walks = Some(cx.background_executor().now());
                self.comments = self.count(cx);
                self.fit(cx);
            }
            None => {
                let on = |held: &(&String, &Vec<Held>)| held.1.iter().any(|held| held.id == *comment);
                if let Some(id) = self.comments.on.iter().find(on).map(|(id, _)| id.clone()) {
                    self.pick_part(&id, cx);
                }
            }
        }
    }

    /// The ways follow each other without an end.
    fn next_way(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.comments.ways.len();
        let here = self.way().and_then(|way| self.comments.ways.iter().position(|id| *id == way.comment));
        let next = match here {
            Some(at) if back => at + count - 1,
            Some(at) => at + 1,
            None => 0,
        };
        if let Some(comment) = self.comments.ways.get(next % count.max(1)).cloned() {
            self.follow(&comment, window, cx);
        }
    }

    /// The squares that go along the way, until they are at its end.
    fn walk(&self, cx: &App) -> Option<MapWalk> {
        let (way, start) = (self.way()?, self.walks.filter(|_| !motion::is_still(cx))?);
        let t = cx.background_executor().now().duration_since(start).as_secs_f32();
        Some(MapWalk { parts: way.path.steps.len(), t }).filter(|walk| !walk.is_over())
    }

    fn set_step(&mut self, step: usize, cx: &mut Context<Self>) {
        let Pick::Way(way) = &mut self.pick else { return };
        let Some(part) = way.path.steps.get(step).map(|step| step.part.clone()) else { return };
        way.step = step;
        self.bring(&part, cx);
        cx.notify();
    }

    fn hear_find(&mut self, _: &Entity<InputState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                if !self.find.read(cx).value().is_empty() {
                    self.pick = Pick::Nothing;
                }
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let text = self.find.read(cx).value();
                let found = |part: &&MapPart| self.shows(part) && light::matches(part, &text);
                let parts = self.level().map(|level| &level.level.parts).into_iter().flatten();
                let found = parts.filter(|_| !text.trim().is_empty()).find(found).map(|part| part.id.clone());
                if let Some(id) = found {
                    self.clear_find(window, cx);
                    self.focus.focus(window, cx);
                    self.pick_part(&id, cx);
                }
            }
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        }
    }

    fn clear_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find.update(cx, |find, cx| find.set_value("", window, cx));
    }

    /// Escape closes what is the nearest to the user: the menu, the search, then the card.
    fn close(&mut self, _: &go::Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.close(window, cx) {
            return cx.notify();
        }
        if !self.find.read(cx).value().is_empty() {
            self.clear_find(window, cx);
            return cx.notify();
        }
        match self.pick {
            Pick::Nothing => cx.propagate(),
            _ => self.unpick(cx),
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if !self.focus.is_focused(window) || held.modified() && !held.shift {
            return;
        }
        match event.keystroke.key.as_str() {
            "0" => self.fit(cx),
            "+" | "=" => self.zoom(STEP, cx),
            "-" => self.zoom(1. / STEP, cx),
            "down" => self.step(false, cx),
            "up" => self.step(true, cx),
            "left" if self.way().is_some() => self.next_way(true, window, cx),
            "right" if self.way().is_some() => self.next_way(false, window, cx),
            "enter" => self.open_code(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The next step of the way, or the next change.
    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        if let Some(way) = self.way() {
            let step = if back { way.step.saturating_sub(1) } else { way.step + 1 };
            return self.set_step(step, cx);
        }
        let changes = self.changes();
        let here = match self.pick {
            Pick::Change(open) => changes.iter().position(|at| *at == open),
            _ => None,
        };
        let next = match here {
            Some(at) if back => at.saturating_sub(1),
            Some(at) => (at + 1).min(changes.len().saturating_sub(1)),
            None => 0,
        };
        if let Some(change) = changes.get(next).filter(|_| Some(next) != here) {
            self.is_unfolded = true;
            self.pick_change(*change, cx);
        }
    }

    fn zoom(&mut self, by: f32, cx: &mut Context<Self>) {
        if let Some(center) = self.sight.center() {
            self.sight.zoom(by, center, true, cx);
        }
        cx.notify();
    }

    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        match event.delta {
            ScrollDelta::Lines(lines) => {
                self.sight.zoom(WHEEL.powf(lines.y.clamp(-3., 3.)), event.position, false, cx);
            }
            // A touchpad moves the map with two fingers.
            ScrollDelta::Pixels(moved) if event.modifiers.secondary(cx) => {
                self.sight.zoom((f32::from(moved.y) * 0.01).exp(), event.position, false, cx);
            }
            ScrollDelta::Pixels(moved) => self.sight.shift(moved.x.into(), moved.y.into(), cx),
        }
        cx.notify();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        self.sight.hold(event.position, cx);
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.sight.drag.is_none() {
            return;
        }
        match event.pressed_button {
            Some(MouseButton::Left) => self.sight.pull(event.position, cx),
            _ => self.sight.drag = None,
        }
        cx.notify();
    }

    /// A click on the empty surface leaves what is picked. The end of a move leaves nothing.
    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.sight.drag.take() else { return };
        if !drag.has_moved && self.way().is_none() {
            self.pick = Pick::Nothing;
        }
        cx.notify();
    }

    fn toggle_menu(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.menu.toggle(shown, window, cx);
        cx.notify();
    }
}

fn spot_of(anchor: &Anchor) -> Spot {
    Spot { path: anchor.path.clone().into(), side: anchor.side, line: anchor.line }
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
