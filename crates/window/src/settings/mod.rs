//! The settings of the app. Each change applies at once.

mod about;
mod app;
mod claude;
mod draw;
mod engine;
mod fields;
mod find;
mod keys;
mod look;
mod memory;
mod notify;
mod places;
mod reviews;
pub(crate) mod row;
mod sign;
mod steps;
mod tickets;
mod updates;

use crate::{
    client::{Ask as _, Connection, News},
    go::Section,
    health::Health,
    setup::{self, Setup},
    texts::Texts,
};
use fields::{Fields, Slot};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, EngineStats, MemoryReport, Query, Reply, Settings, WorkspaceId, replica::Touch};
use std::time::{Duration, Instant};
use ui::prelude::*;

/// The numbers of the engine change all the time.
const FRESH: Duration = Duration::from_secs(5);

/// The sections of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Look,
    Notify,
    Keys,
    Places,
    Tickets,
    Reviews,
    Steps,
    Claude,
    Setup,
    Engine,
    Faults,
    About,
}

type Named = (Part, Icon, &'static str);

/// The sections with the same use, in order.
const GROUPS: [(&str, &[Named]); 3] = [
    (
        "General",
        &[
            (Part::Look, Icon::Sun, "Appearance"),
            (Part::Notify, Icon::Bell, "Notifications"),
            (Part::Keys, Icon::Rule, "Shortcuts"),
        ],
    ),
    (
        "Work",
        &[
            (Part::Places, Icon::Folder, "Workspaces and repos"),
            (Part::Tickets, Icon::Ticket, "Tickets"),
            (Part::Reviews, Icon::Pull, "Reviews"),
            (Part::Steps, Icon::Plan, "Steps and agents"),
            (Part::Claude, Icon::Message, "Claude"),
        ],
    ),
    (
        "System",
        &[
            (Part::Setup, Icon::Setup, "Setup"),
            (Part::Engine, Icon::Gauge, "Engine"),
            (Part::Faults, Icon::Bug, "App errors"),
            (Part::About, Icon::Eye, "About"),
        ],
    ),
];

impl Part {
    fn all() -> impl Iterator<Item = Named> {
        GROUPS.into_iter().flat_map(|(_, parts)| parts.iter().copied())
    }

    fn name(self) -> &'static str {
        Self::all().find(|(part, ..)| *part == self).map_or("", |(.., name)| name)
    }
}

/// The texts have a page of their own, so they have no part.
fn part_of(section: Section) -> Option<Part> {
    Some(match section {
        Section::Notifications => Part::Notify,
        Section::Reviews => Part::Reviews,
        Section::Tickets => Part::Tickets,
        Section::Steps => Part::Steps,
        Section::Claude => Part::Claude,
        Section::Workspaces => Part::Places,
        Section::Appearance => Part::Look,
        Section::Keys => Part::Keys,
        Section::Setup => Part::Setup,
        Section::Maintainer => Part::Faults,
        Section::Engine | Section::Memory => Part::Engine,
        Section::About => Part::About,
        Section::Texts => return None,
    })
}

pub struct SettingsPage {
    part: Part,
    /// The field that finds a setting. With a text, the results take the place of the open section.
    find: Entity<InputState>,
    scroll: ScrollHandle,
    /// The rows of the memory go to the top of the page when their numbers come.
    to_memory: bool,
    fields: Fields,
    /// What is wrong in a field.
    problem: Option<(Slot, &'static str)>,
    /// The form of the token is open.
    token: bool,
    tracker: tickets::Access,
    shared: steps::Shared,
    calls: notify::Calls,
    setup: Entity<Setup>,
    /// The workspace of the window.
    here: Option<WorkspaceId>,
    /// The workspace that the section shows in place of the one of the window.
    place: Option<WorkspaceId>,
    naming: Option<places::Naming>,
    /// The workspace that the user wants to delete, before the second click.
    removing: Option<WorkspaceId>,
    /// The look that the user chose and that the engine did not confirm yet.
    draft: crate::sign::Draft,
    /// The page of the texts. It keeps the drafts when the user goes back to the settings.
    texts: Option<Entity<Texts>>,
    in_texts: bool,
    stats: Option<EngineStats>,
    memory: Option<MemoryReport>,
    /// The last frame of the page. The numbers stop when the page is not on the screen.
    drawn: Instant,
    health: Entity<Health>,
    focus: FocusHandle,
    clock: Option<Task<()>>,
    _watch: Vec<Subscription>,
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let fields = Fields::new(window, cx);
            let client = cx.client();
            let mut watch = fields.watch(window, cx);
            watch.push(
                cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| this.hear(news, window, cx)),
            );
            let health = Health::new(cx);
            watch.push(cx.observe(&health, |_, _, cx| cx.notify()));
            let update = crate::update::entity(cx);
            watch.push(cx.observe(&update, |_, _, cx| cx.notify()));
            let setup = Setup::new(window, cx);
            watch.push(cx.observe(&setup, |_, _, cx| cx.notify()));
            let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
            watch.push(cx.subscribe_in(&find, window, Self::searched));
            let (calls, focused) = notify::Calls::new(window, cx);
            watch.extend(focused);
            let mut this = Self {
                part: Part::Look,
                find,
                scroll: ScrollHandle::new(),
                to_memory: false,
                fields,
                problem: None,
                token: false,
                tracker: Default::default(),
                shared: Default::default(),
                calls,
                setup,
                here: None,
                place: None,
                naming: None,
                removing: None,
                draft: Default::default(),
                texts: None,
                in_texts: false,
                stats: None,
                memory: None,
                drawn: Instant::now(),
                health,
                focus: cx.focus_handle(),
                clock: None,
                _watch: watch,
            };
            this.load(window, cx);
            this
        })
    }

    pub fn show(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        match part_of(section) {
            Some(part) => self.go_to(part, window, cx),
            None => self.open_texts(window, cx),
        }
        self.to_memory = section == Section::Memory;
        self.show_memory();
        self.count(cx);
    }

    /// The workspace of the window. The section of the workspaces starts on it.
    pub fn set_workspace(&mut self, workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut Context<Self>) {
        if self.here != workspace {
            self.here = workspace;
            self.show_place(None, window, cx);
        }
    }

    fn show_memory(&self) {
        if self.to_memory {
            self.scroll.scroll_to_top_of_item(engine::MEMORY);
        }
    }

    fn open_texts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.in_texts = true;
        self.texts.get_or_insert_with(|| Texts::new(window, cx)).focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn close_texts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.in_texts = false;
        self.focus.focus(window, cx);
        cx.notify();
    }

    fn go_to(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) {
        self.in_texts = false;
        self.to_memory = false;
        self.end_search(window, cx);
        if self.part != part {
            self.part = part;
            self.tracker.close();
            self.scroll.set_offset(Point::default());
        }
        match part {
            Part::Places => self.show_place(None, window, cx),
            Part::Tickets => self.read_statuses(cx),
            Part::Setup => {
                self.setup.update(cx, Setup::check);
                setup::seen(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fill(window, cx);
        self.count(cx);
    }

    /// Shows the values of now, except where the user writes and where a wrong text has its reason under it.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        self.fields.fill(&settings, self.problem.map(|(slot, _)| slot), window, cx);
        self.fill_name(window, cx);
    }

    /// Asks for the numbers of the engine and for the memory of the app, then again while the page is on the screen.
    fn count(&mut self, cx: &mut Context<Self>) {
        self.drawn = Instant::now();
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                crate::memory::measure(cx).await;
                let Ok((stats, memory)) = this.update(cx, |_, cx| (cx.ask(Query::EngineStats), cx.ask(Query::Memory)))
                else {
                    return;
                };
                let Ok(Reply::Stats(stats)) = stats.await else { return };
                let memory = match memory.await {
                    Ok(Reply::Memory(report)) => Some(*report),
                    _ => None,
                };
                let shown = this.update(cx, |this, cx| {
                    this.stats = Some(stats);
                    let first = this.memory.is_none() && memory.is_some();
                    this.memory = memory;
                    if first {
                        this.show_memory();
                    }
                    cx.notify();
                    this.drawn.elapsed() < FRESH * 2
                });
                if !shown.unwrap_or(false) {
                    return;
                }
                cx.background_executor().timer(FRESH).await;
            }
        }));
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        match news {
            News::Loaded => self.load(window, cx),
            News::Live(live) => {
                if !self.tracker.hear(live) {
                    return;
                }
            }
            News::Refused(_) => self.forget(window, cx),
            // The answer of a change that was on its way does not come.
            News::Connection if cx.client().read(cx).connection == Connection::Lost => {
                self.tracker.stop_checking();
                self.forget(window, cx);
            }
            News::Touch(Touch::Shell) => {
                self.draft.settle(false, cx);
                self.fill(window, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    /// The engine did not take what the user chose.
    fn forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.settle(true, cx);
        self.fill(window, cx);
    }

    /// What the user chose last, also before the engine confirms it.
    fn settings(&self, cx: &App) -> Settings {
        cx.settings().over(&cx.replica().settings)
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let mut settings = self.settings(cx);
        change(&mut settings);
        cx.command(Command::UpdateSettings(settings.into()));
        cx.notify();
    }

    fn typed(
        &mut self,
        slot: Slot,
        field: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change if self.problem.is_some_and(|(wrong, _)| wrong == slot) => {
                self.problem = None;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => self.accept(slot, field, window, cx),
            // A word is complete only with Enter. The token needs a click on its button.
            InputEvent::Blur if slot.is_single() => self.accept(slot, field, window, cx),
            _ => {}
        }
    }

    fn accept(&mut self, slot: Slot, field: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        let text = field.read(cx).value().trim().to_string();
        if slot == Slot::Token {
            return self.save_token(window, cx);
        }
        if slot == Slot::TrackerToken {
            return self.save_tracker_token(window, cx);
        }
        let mut settings = self.settings(cx);
        let before = settings.clone();
        if let Err(problem) = slot.put(&mut settings, &text) {
            self.problem = Some((slot, problem));
            return cx.notify();
        }
        self.problem = None;
        if !slot.is_single() {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
        if settings != before {
            self.change(|old| *old = settings, cx);
        }
        self.fill(window, cx);
        cx.notify();
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let page = window.viewport_size().height * 0.7;
        let most = self.scroll.max_offset().y;
        let step = match event.keystroke.key.as_str() {
            "down" => px(60.),
            "up" => px(-60.),
            "pagedown" | "space" => page,
            "pageup" => -page,
            "home" => -most,
            "end" => most,
            _ => return,
        };
        self.to_memory = false;
        let at = self.scroll.offset();
        self.scroll.set_offset(point(at.x, (at.y - step).clamp(-most, px(0.))));
        cx.stop_propagation();
        cx.notify();
    }
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let texts = self.texts.as_ref().filter(|_| self.in_texts);
        texts.map_or_else(|| self.focus.clone(), |texts| texts.focus_handle(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_section_has_a_part() {
        let sections = [Section::Notifications, Section::Reviews, Section::Setup, Section::Memory];
        assert_eq!(sections.map(part_of), [Part::Notify, Part::Reviews, Part::Setup, Part::Engine].map(Some));
    }

    #[test]
    fn each_part_has_its_own_name() {
        let names: std::collections::BTreeSet<_> = Part::all().map(|(part, ..)| part.name()).collect();
        assert_eq!((names.len(), Part::all().count()), (12, 12));
    }
}
