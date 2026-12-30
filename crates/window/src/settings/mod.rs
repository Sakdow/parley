//! The settings of the app. Each change applies at once.

mod about;
mod app;
mod claude;
mod draw;
mod engine;
mod fields;
mod keys;
mod memory;
mod places;
mod reviews;
mod row;
mod sign;
mod steps;
mod tickets;

use crate::{
    client::{Ask as _, News},
    go::Section,
    health::Health,
    texts::Texts,
};
use fields::{Fields, Slot};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{
    Command, EngineStats, Forge, Maintainer, MemoryReport, Query, Reply, Settings, TrackerSettings, WorkspaceId,
    replica::Touch,
};
use std::time::{Duration, Instant};
use ui::prelude::*;

/// The numbers of the engine change all the time.
const FRESH: Duration = Duration::from_secs(5);

/// The sections of the page, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Notify,
    Reviews,
    Tickets,
    Steps,
    Claude,
    Places,
    Look,
    Keys,
    Faults,
    Engine,
    About,
}

impl Part {
    const ALL: [(Self, Icon, &'static str); 11] = [
        (Self::Notify, Icon::Bell, "Notifications"),
        (Self::Reviews, Icon::Pull, "Reviews"),
        (Self::Tickets, Icon::Ticket, "Tickets"),
        (Self::Steps, Icon::Plan, "Steps and agents"),
        (Self::Claude, Icon::Message, "Claude"),
        (Self::Places, Icon::Folder, "Workspaces and repos"),
        (Self::Look, Icon::Sun, "Appearance"),
        (Self::Keys, Icon::Rule, "Shortcuts"),
        (Self::Faults, Icon::Bug, "App errors"),
        (Self::Engine, Icon::Gauge, "Engine"),
        (Self::About, Icon::Eye, "About"),
    ];

    fn name(self) -> &'static str {
        Self::ALL.iter().find(|(part, ..)| *part == self).map_or("", |(.., name)| *name)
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
        Section::Maintainer => Part::Faults,
        Section::Engine | Section::Memory => Part::Engine,
        Section::About => Part::About,
        Section::Texts => return None,
    })
}

pub struct SettingsPage {
    part: Part,
    scroll: ScrollHandle,
    /// The rows of the memory go to the top of the page when their numbers come.
    to_memory: bool,
    /// What the user chose and what the engine did not confirm yet. A second change starts from it.
    wanted: Option<Settings>,
    fields: Fields,
    /// What is wrong in a field.
    problem: Option<(Slot, &'static str)>,
    /// The form of the token is open.
    token: bool,
    tracker: tickets::Access,
    shared: steps::Shared,
    /// The workspace of the window.
    here: Option<WorkspaceId>,
    /// The workspace that the section shows in place of the one of the window.
    place: Option<WorkspaceId>,
    naming: Option<places::Naming>,
    /// The user wants to delete the workspace, before the second click.
    removing: bool,
    /// The look of the workspace is open under its row.
    styling: bool,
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

/// What the user chose, with the parts that only the engine writes.
fn merged(wanted: &Settings, now: &Settings) -> Settings {
    let maintainer = match (&wanted.maintainer, &now.maintainer) {
        (Some(wanted), Some(now)) => Some(Maintainer { on: wanted.on, per_hour: wanted.per_hour, ..now.clone() }),
        (_, now) => now.clone(),
    };
    let forge = Forge { has_token: now.forge.has_token, ..wanted.forge.clone() };
    let tracker = TrackerSettings { has_token: now.tracker.has_token, ..wanted.tracker.clone() };
    Settings { forge, tracker, maintainer, ..wanted.clone() }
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
            let mut this = Self {
                part: Part::Notify,
                scroll: ScrollHandle::new(),
                to_memory: false,
                wanted: None,
                fields,
                problem: None,
                token: false,
                tracker: Default::default(),
                shared: Default::default(),
                here: None,
                place: None,
                naming: None,
                removing: false,
                styling: false,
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
        if self.part != part {
            self.part = part;
            self.scroll.set_offset(Point::default());
        }
        match part {
            Part::Places => self.show_place(None, window, cx),
            Part::Tickets => self.read_statuses(cx),
            _ => {}
        }
        cx.notify();
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        self.fields.fill(&settings, window, cx);
        self.fill_name(window, cx);
        self.count(cx);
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
            News::Refused(_) => {
                self.wanted = None;
                self.draft.settle(true, cx);
            }
            News::Touch(Touch::Shell) => {
                self.draft.settle(false, cx);
                let now = &cx.replica().settings;
                if self.wanted.as_ref().is_some_and(|wanted| merged(wanted, now) == *now) {
                    self.wanted = None;
                }
                let settings = self.settings(cx);
                self.fields.fill(&settings, window, cx);
                self.fill_name(window, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    fn settings(&self, cx: &App) -> Settings {
        match &self.wanted {
            Some(wanted) => merged(wanted, &cx.replica().settings),
            None => cx.settings().clone(),
        }
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let mut settings = self.settings(cx);
        change(&mut settings);
        cx.command(Command::UpdateSettings(settings.clone().into()));
        self.wanted = Some(settings);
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
    fn a_choice_keeps_what_the_engine_wrote() {
        let link = |on, thread: Option<&str>| Maintainer {
            on,
            workspace: "w".into(),
            source: "/src".into(),
            repo: None,
            thread: thread.map(Into::into),
            per_hour: 6,
        };
        let mut now = Settings { maintainer: Some(link(true, Some("t"))), ..Settings::default() };
        now.forge.has_token = true;
        now.tracker.has_token = true;
        let wanted = Settings { text_size: 1.1, maintainer: Some(link(false, None)), ..Settings::default() };
        let merged = merged(&wanted, &now);
        assert!(merged.forge.has_token && merged.tracker.has_token);
        assert_eq!(merged.text_size, 1.1);
        assert_eq!(merged.maintainer, Some(link(false, Some("t"))));
    }

    #[test]
    fn each_section_has_a_part() {
        let sections = [Section::Notifications, Section::Reviews, Section::Steps, Section::Memory];
        assert_eq!(sections.map(part_of), [Part::Notify, Part::Reviews, Part::Steps, Part::Engine].map(Some));
    }
}
