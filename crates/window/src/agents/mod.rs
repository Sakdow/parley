//! The agents that work, their profiles and the steps of a work. The user owns the profiles, the steps and the lists.

mod activity;
mod draw;
mod ends;
mod list;
mod place;
mod profile;
mod room;
mod sheet;
mod step;
mod talk;
mod team_room;

use crate::client::{Ask as _, News, THREAD_PAGE};
use activity::Activity;
use ends::Ends;
pub use ends::lead_face;
use list::ListPage;
use profile::ProfilePage;
use protocol::{Profile, Query, StepList, StepModel, ThreadId, WorkspaceId, replica::Touch};
use room::{Now, Room};
use sheet::Open;
use std::collections::HashSet;
use step::StepPage;
use talk::{AgentTalk, Pick};
use ui::{pixel::spot_of, prelude::*};

pub use draw::{copy_of, track_of};
pub use list::sum_of;
pub use place::Place;
pub use room::{Row, Who, name_in, row};
pub use sheet::step_text;
pub use team_room::TeamRoom;

/// The agents that ended today and that the page shows.
const ENDED: usize = 12;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Work,
    Activity,
    Profiles,
    Steps,
}

/// What the page shows beside its list.
#[derive(Debug, Clone, PartialEq)]
pub enum Shown {
    Agent(Who),
    /// By its id, like the two others.
    Profile(String),
    Step(String),
    List(String),
}

impl Shown {
    fn tab(&self) -> Tab {
        match self {
            Self::Agent(_) => Tab::Work,
            Self::Profile(_) => Tab::Profiles,
            Self::Step(_) | Self::List(_) => Tab::Steps,
        }
    }
}

enum Side {
    Agent(Entity<AgentTalk>),
    Profile(Entity<ProfilePage>),
    Step(Entity<StepPage>),
    List(Entity<ListPage>),
}

pub struct AgentsPage {
    workspace: Option<WorkspaceId>,
    tab: Tab,
    /// What the user picked in each tab.
    picked: [Option<Shown>; 4],
    side: Option<(Side, Subscription)>,
    /// The conversations where Claude works.
    rooms: Vec<Room>,
    /// The conversations that the user folded.
    folded: HashSet<ThreadId>,
    /// The agents that ended today in the other conversations, with the title of their work.
    ended: Vec<(Row, String)>,
    /// The threads that this page keeps in the replica.
    watched: HashSet<ThreadId>,
    activity: Activity,
    ends: Ends,
    /// Something changed since the last frame. A page that is not on the screen reads nothing.
    stale: bool,
    focus: FocusHandle,
    _news: Subscription,
    _shown: Subscription,
}

/// Asks for the last turns of a thread, when no view has them.
fn read(thread: &ThreadId, cx: &mut App) {
    if !cx.replica().open.contains_key(thread) {
        let query = Query::Thread { thread: thread.clone(), before: None, limit: THREAD_PAGE };
        cx.ask(query).detach();
    }
}

impl AgentsPage {
    pub fn new(workspace: Option<WorkspaceId>, _: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            workspace,
            tab: Tab::default(),
            picked: [const { None }; 4],
            side: None,
            rooms: Vec::new(),
            folded: HashSet::new(),
            ended: Vec::new(),
            watched: HashSet::new(),
            activity: Activity::default(),
            ends: Ends::default(),
            stale: true,
            focus: cx.focus_handle(),
            _news: cx.subscribe(&cx.client(), |this: &mut Self, _, news: &News, cx| {
                let is_mine = match news {
                    News::Loaded => {
                        this.watched.iter().for_each(|thread| read(thread, cx));
                        this.activity.forget(None);
                        this.ends.forget();
                        true
                    }
                    News::Touch(Touch::Thread(thread)) => {
                        this.activity.forget(Some(thread));
                        this.watched.contains(thread)
                    }
                    News::Touch(_) => true,
                    _ => false,
                };
                if is_mine {
                    this.stale = true;
                    cx.notify();
                }
            }),
            _shown: cx.on_release(|this, cx| this.unwatch(HashSet::new(), cx)),
        })
    }

    /// Shows an agent, a profile, a step or a list.
    pub fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.turn_to(shown.tab(), cx);
        self.picked[self.tab as usize] = Some(shown);
        self.focus.focus(window, cx);
    }

    /// The thread of the conversation on the side.
    pub fn thread(&self, cx: &App) -> Option<ThreadId> {
        match &self.side {
            Some((Side::Agent(talk), _)) => Some(talk.read(cx).who().thread.clone()),
            _ => None,
        }
    }

    /// The page leaves the screen. It keeps what the user picked, and no conversation.
    pub fn rest(&mut self, cx: &mut Context<Self>) {
        self.side = None;
        self.stale = true;
        self.activity.rest();
        self.ends.forget();
        self.unwatch(HashSet::new(), cx);
    }

    fn turn_to(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if tab != self.tab {
            self.activity.rest();
            self.ends.forget();
        }
        self.tab = tab;
        self.stale = true;
        cx.notify();
    }

    /// Lets go the threads that are not in `kept`.
    fn unwatch(&mut self, kept: HashSet<ThreadId>, cx: &mut App) {
        for gone in self.watched.difference(&kept) {
            cx.client().update(cx, |client, _| client.hide(gone));
        }
        self.watched.retain(|thread| kept.contains(thread));
    }

    fn watch(&mut self, cx: &mut App) {
        let threads = self.workspace.as_ref().map(|workspace| room::threads_of(workspace, cx)).unwrap_or_default();
        self.unwatch(threads.iter().cloned().collect(), cx);
        for thread in threads {
            if self.watched.insert(thread.clone()) {
                cx.client().update(cx, |client, _| client.show(&thread));
                read(&thread, cx);
            }
        }
    }

    fn lay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("agents.rows").entered();
        if std::mem::take(&mut self.stale) && matches!(self.tab, Tab::Work | Tab::Activity) {
            self.watch(cx);
            let moves = self.ends.look(self.watched.iter(), cx);
            let place = match self.tab {
                Tab::Activity => Some(self.activity.place()),
                _ => spot_of(SPLIT_LIST, window, cx),
            };
            if let Some(place) = place {
                moves.send(place, window, cx);
            }
            match self.tab {
                Tab::Activity => self.find_activity(window, cx),
                _ => self.find_rooms(cx),
            }
        }
        let shown = self.shown(cx);
        if let Some(shown) = shown
            && !self.has(&shown, cx)
        {
            self.side = self.side_of(shown, window, cx);
        }
    }

    fn find_rooms(&mut self, cx: &App) {
        let (replica, now, zone) = (cx.replica(), cx.now(), cx.zone());
        let threads = self.workspace.as_ref().map(|workspace| room::threads_of(workspace, cx)).unwrap_or_default();
        let threads = threads.iter().filter_map(|id| replica.threads.get(id));
        let (at_work, others): (Vec<_>, Vec<_>) = threads.partition(|thread| room::is_at_work(thread));
        self.rooms = at_work.into_iter().map(|thread| Room::of(thread, cx)).collect();
        let ended = others.into_iter().map(|thread| Room::of(thread, cx)).flat_map(|room| {
            let title = room.place.title;
            let today = move |row: &Row| row.ended.is_some_and(|at| crate::words::same_day(now, at, zone));
            room.helpers.into_iter().filter(today).map(move |row| (row, title.clone()))
        });
        self.ended = ended.collect();
        self.ended.sort_by_key(|(row, _)| std::cmp::Reverse(row.ended));
        self.ended.truncate(ENDED);
    }

    fn rows(&self) -> impl Iterator<Item = &Row> {
        self.rooms.iter().flat_map(Room::rows).chain(self.ended.iter().map(|(row, _)| row))
    }

    /// What the user picked in this tab, or its first line.
    fn shown(&self, cx: &App) -> Option<Shown> {
        let crew = &cx.replica().settings.crew;
        let picked = self.picked[self.tab as usize].clone();
        match self.tab {
            Tab::Work => {
                // The list leaves out the old agents. A line of the conversation of their leader still opens them.
                let is_known = |who: &Who| {
                    let open = cx.replica().open.get(&who.thread).zip(who.call.as_deref());
                    open.is_some_and(|(open, call)| crate::team::of(open).iter().any(|agent| agent.call() == call))
                };
                let is_here = |shown: &Shown| match shown {
                    Shown::Agent(who) => self.rows().any(|row| row.who == *who) || is_known(who),
                    _ => false,
                };
                // The page does not turn under a message that the user writes.
                let written = || match &self.side {
                    Some((Side::Agent(talk), _)) if talk.read(cx).is_written(cx) => {
                        Some(Shown::Agent(talk.read(cx).who().clone()))
                    }
                    _ => None,
                };
                let first = || {
                    let helper = self.rows().find(|row| row.who.call.is_some() && row.now != Now::Still);
                    helper.or_else(|| self.rows().next()).map(|row| Shown::Agent(row.who.clone()))
                };
                picked.filter(is_here).or_else(written).or_else(first)
            }
            Tab::Activity => None,
            Tab::Profiles => picked.filter(|shown| self.exists(shown, cx)).or_else(|| {
                let profiles = crew.profiles(self.workspace.as_ref());
                let own = profiles.iter().find(|profile| !Profile::is_of_the_app(&profile.id));
                own.or(profiles.first()).map(|profile| Shown::Profile(profile.id.clone()))
            }),
            Tab::Steps => {
                picked.filter(|shown| self.exists(shown, cx)).or_else(|| Some(Shown::List(crew.first_list().id)))
            }
        }
    }

    /// The settings have it, or it is on the page and on its way to the settings.
    fn exists(&self, shown: &Shown, cx: &App) -> bool {
        let crew = &cx.replica().settings.crew;
        let is_known = match shown {
            Shown::Agent(_) => false,
            Shown::Profile(id) => crew.profile(id).is_some(),
            Shown::Step(id) => crew.step(id).is_some(),
            Shown::List(id) => crew.lists().iter().any(|list| &list.id == id),
        };
        is_known || self.has(shown, cx)
    }

    /// The side of the page shows it already.
    fn has(&self, shown: &Shown, cx: &App) -> bool {
        match (self.side.as_ref().map(|(side, _)| side), shown) {
            (Some(Side::Agent(talk)), Shown::Agent(who)) => talk.read(cx).who() == who,
            (Some(Side::Profile(page)), Shown::Profile(id)) => page.read(cx).id() == id,
            (Some(Side::Step(page)), Shown::Step(id)) => page.read(cx).id() == id,
            (Some(Side::List(page)), Shown::List(id)) => page.read(cx).id() == id,
            _ => false,
        }
    }

    fn side_of(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) -> Option<(Side, Subscription)> {
        let crew = cx.replica().settings.crew.clone();
        Some(match shown {
            Shown::Agent(who) => {
                let talk = AgentTalk::new(who, true, window, cx);
                let heard = cx.subscribe_in(&talk, window, |this: &mut Self, _, Pick(who), window, cx| {
                    this.show(Shown::Agent(who.clone()), window, cx);
                });
                (Side::Agent(talk), heard)
            }
            Shown::Profile(id) => {
                let page = ProfilePage::new(crew.profile(&id)?, self.workspace.clone(), false, window, cx);
                let heard = cx.subscribe_in(&page, window, Self::open);
                (Side::Profile(page), heard)
            }
            Shown::Step(id) => {
                let page = StepPage::new(crew.step(&id)?, false, window, cx);
                let heard = cx.subscribe_in(&page, window, Self::open);
                (Side::Step(page), heard)
            }
            Shown::List(id) => {
                let list = crew.lists().into_iter().find(|list| list.id == id)?;
                let page = ListPage::new(list, false, window, cx);
                let heard = cx.subscribe_in(&page, window, Self::open);
                (Side::List(page), heard)
            }
        })
    }

    /// A page made something, or the user follows one of its links.
    fn open<T: 'static>(&mut self, _: &Entity<T>, open: &Open, window: &mut Window, cx: &mut Context<Self>) {
        match open {
            Open::Renamed(shown) => {
                self.picked[self.tab as usize] = Some(shown.clone());
                cx.notify();
            }
            Open::Gone => {
                (self.side, self.picked[self.tab as usize]) = (None, None);
                cx.notify();
            }
            Open::Show(shown) => self.show(shown.clone(), window, cx),
            Open::NewProfile(profile) => self.make_profile((**profile).clone(), window, cx),
            Open::NewStep(step) => self.make_step((**step).clone(), window, cx),
            Open::NewList(list) => self.make_list(list.clone(), window, cx),
        }
    }

    /// A new object shows before the engine confirms it.
    fn make_profile(&mut self, profile: Profile, window: &mut Window, cx: &mut Context<Self>) {
        let id = cx.settings().crew.new_id(if profile.name.is_empty() { "agent" } else { &profile.name });
        let profile = Profile { id: id.clone(), ..profile };
        sheet::change(cx, |crew| crew.keep_profile(profile.clone()));
        let page = ProfilePage::new(profile, self.workspace.clone(), true, window, cx);
        page.focus_handle(cx).focus(window, cx);
        let heard = cx.subscribe_in(&page, window, Self::open);
        (self.tab, self.side) = (Tab::Profiles, Some((Side::Profile(page), heard)));
        self.picked[Tab::Profiles as usize] = Some(Shown::Profile(id));
        cx.notify();
    }

    fn make_step(&mut self, step: StepModel, window: &mut Window, cx: &mut Context<Self>) {
        let id = cx.settings().crew.new_id(if step.name.is_empty() { "step" } else { &step.name });
        let step = StepModel { id: id.clone(), ..step };
        sheet::change(cx, |crew| crew.keep_step(step.clone()));
        let page = StepPage::new(step, true, window, cx);
        page.focus_handle(cx).focus(window, cx);
        let heard = cx.subscribe_in(&page, window, Self::open);
        (self.tab, self.side) = (Tab::Steps, Some((Side::Step(page), heard)));
        self.picked[Tab::Steps as usize] = Some(Shown::Step(id));
        cx.notify();
    }

    fn make_list(&mut self, list: StepList, window: &mut Window, cx: &mut Context<Self>) {
        let id = cx.settings().crew.new_id(&list.name);
        let list = StepList { id: id.clone(), ..list };
        sheet::change(cx, |crew| crew.keep_list(list.clone()));
        let page = ListPage::new(list, true, window, cx);
        page.focus_handle(cx).focus(window, cx);
        let heard = cx.subscribe_in(&page, window, Self::open);
        (self.tab, self.side) = (Tab::Steps, Some((Side::List(page), heard)));
        self.picked[Tab::Steps as usize] = Some(Shown::List(id));
        cx.notify();
    }

    /// The lines of the tab, in the order of the screen.
    fn lines(&self, cx: &App) -> Vec<Shown> {
        let crew = &cx.replica().settings.crew;
        match self.tab {
            Tab::Work => {
                let rooms = self.rooms.iter().filter(|room| !self.folded.contains(&room.thread));
                let rows = rooms.flat_map(Room::rows).chain(self.ended.iter().map(|(row, _)| row));
                rows.map(|row| Shown::Agent(row.who.clone())).collect()
            }
            Tab::Activity => Vec::new(),
            Tab::Profiles => {
                let (own, app) =
                    draw::parted(crew.profiles(self.workspace.as_ref()), |one| &one.id, Profile::is_of_the_app);
                own.into_iter().chain(app).map(|profile| Shown::Profile(profile.id)).collect()
            }
            Tab::Steps => {
                let (own, app) = draw::parted(crew.steps(), |one| &one.id, StepModel::is_of_the_app);
                let lists = crew.lists().into_iter().map(|list| Shown::List(list.id));
                lists.chain(own.into_iter().chain(app).map(|step| Shown::Step(step.id))).collect()
            }
        }
    }

    /// The arrows move in the list and between the tabs. Enter goes to what the page shows.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        const TABS: [Tab; 4] = [Tab::Work, Tab::Activity, Tab::Profiles, Tab::Steps];
        if event.keystroke.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        let key = event.keystroke.key.as_str();
        if self.tab == Tab::Activity && self.activity_key(key, window, cx) {
            return cx.stop_propagation();
        }
        match key {
            "down" => self.step(1, window, cx),
            "up" => self.step(-1, window, cx),
            "right" => self.turn_to(TABS[(self.tab as usize + 1).min(TABS.len() - 1)], cx),
            "left" => self.turn_to(TABS[(self.tab as usize).saturating_sub(1)], cx),
            "enter" => match self.side.as_ref().map(|(side, _)| side) {
                Some(Side::Agent(page)) => page.focus_handle(cx).focus(window, cx),
                Some(Side::Profile(page)) => page.focus_handle(cx).focus(window, cx),
                Some(Side::Step(page)) => page.focus_handle(cx).focus(window, cx),
                Some(Side::List(page)) => page.focus_handle(cx).focus(window, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Escape gives the keyboard back to the list. The conversation of a leader keeps its own keys.
    fn leave_side(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_thread = matches!(self.shown(cx), Some(Shown::Agent(Who { call: None, .. })));
        if event.keystroke.key == "escape" && !is_thread && !self.focus.is_focused(window) {
            self.focus.focus(window, cx);
            cx.stop_propagation();
        }
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.lines(cx);
        let shown = self.shown(cx);
        let here = lines.iter().position(|line| Some(line) == shown.as_ref());
        // The agent on the side can be in a folded conversation.
        let next = here.map_or(0, |here| here.saturating_add_signed(by).min(lines.len().saturating_sub(1)));
        if let Some(line) = lines.into_iter().nth(next) {
            self.show(line, window, cx);
        }
    }
}

impl Focusable for AgentsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AgentsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.agents").entered();
        self.lay(window, cx);
        if self.tab == Tab::Activity {
            let (head, page) = (self.head(cx), self.activity_page(window, cx));
            return score_page("agents", "Agents", &self.focus, head, page)
                .capture_key_down(cx.listener(Self::key_down))
                .into_any_element();
        }
        let side = match self.side.as_ref().map(|(side, _)| side) {
            Some(Side::Agent(page)) => page.clone().into_any_element(),
            Some(Side::Profile(page)) => page.clone().into_any_element(),
            Some(Side::Step(page)) => page.clone().into_any_element(),
            Some(Side::List(page)) => page.clone().into_any_element(),
            None => Empty::calm("No agent works", "Each thread where Claude works shows here, with its agents.")
                .into_any_element(),
        };
        let list = self.list(cx);
        split_page("agents", "Agents", &self.focus, list, side, cx)
            .capture_key_down(cx.listener(Self::key_down))
            .on_key_down(cx.listener(Self::leave_side))
            .into_any_element()
    }
}
