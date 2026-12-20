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

use crate::{
    client::{Ask as _, News},
    go::Section,
    health::Health,
    texts::Texts,
};
use fields::{Fields, Slot};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{
    Command, EngineStats, Forge, Maintainer, MemoryReport, ObjectiveTemplate, Query, Reply, Settings, WorkspaceId,
    WorkspaceLook, replica::Touch,
};
use std::time::{Duration, Instant};
use ui::prelude::*;

/// The numbers of the engine change all the time.
const FRESH: Duration = Duration::from_secs(5);

/// The parts of the page, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Notify,
    Reviews,
    Claude,
    Places,
    Look,
    Keys,
    Faults,
    Engine,
    Memory,
    About,
}

impl Part {
    const ALL: [(Self, &'static str); 10] = [
        (Self::Notify, "Notify me when"),
        (Self::Reviews, "Reviews"),
        (Self::Claude, "Claude"),
        (Self::Places, "Workspaces and repos"),
        (Self::Look, "Appearance"),
        (Self::Keys, "Shortcuts"),
        (Self::Faults, "App errors"),
        (Self::Engine, "Engine"),
        (Self::Memory, "Memory"),
        (Self::About, "About"),
    ];
}

/// The texts have a page of their own, so they have no part.
fn part_of(section: Section) -> Option<Part> {
    Some(match section {
        Section::Notifications => Part::Notify,
        Section::Reviews => Part::Reviews,
        Section::Claude => Part::Claude,
        Section::Workspaces => Part::Places,
        Section::Appearance => Part::Look,
        Section::Keys => Part::Keys,
        Section::Maintainer => Part::Faults,
        Section::Engine => Part::Engine,
        Section::Memory => Part::Memory,
        Section::About => Part::About,
        Section::Texts => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenMenu {
    Objective,
    Model,
    Mode,
}

struct Renaming {
    workspace: WorkspaceId,
    input: Entity<InputState>,
    _typed: Subscription,
}

pub struct SettingsPage {
    list: ListState,
    /// The index in `Part::ALL` of the part at the top.
    current: usize,
    /// What the user chose and what the engine did not confirm yet. A second change starts from it.
    wanted: Option<Settings>,
    menu: Option<OpenMenu>,
    fields: Fields,
    /// What is wrong in a field.
    problem: Option<(Slot, &'static str)>,
    /// The form of the token is open.
    token: bool,
    renaming: Option<Renaming>,
    /// The workspace that the user wants to remove, before the second click.
    removing: Option<WorkspaceId>,
    /// The workspace whose look is open below its line.
    styling: Option<WorkspaceId>,
    /// The look that the user chose and that the engine did not confirm yet.
    wanted_look: Option<(WorkspaceId, WorkspaceLook)>,
    objectives: Vec<ObjectiveTemplate>,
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
    Settings { forge: Forge { has_token: now.forge.has_token, ..wanted.forge.clone() }, maintainer, ..wanted.clone() }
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
            let list = ListState::new(Part::ALL.len(), ListAlignment::Top, px(600.));
            let this = cx.weak_entity();
            list.set_scroll_handler(move |event, _, cx| {
                let top = event.visible_range.start;
                let _ = this.update(cx, |this, cx| {
                    if this.current != top {
                        this.current = top;
                        cx.notify();
                    }
                });
            });
            let mut this = Self {
                list,
                current: 0,
                wanted: None,
                menu: None,
                fields,
                problem: None,
                token: false,
                renaming: None,
                removing: None,
                styling: None,
                wanted_look: None,
                objectives: Vec::new(),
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
            Some(part) => self.go_to(part, cx),
            None => self.open_texts(window, cx),
        }
        self.count(cx);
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

    fn go_to(&mut self, part: Part, cx: &mut Context<Self>) {
        self.in_texts = false;
        let at = Part::ALL.iter().position(|(known, _)| *known == part).unwrap_or(0);
        self.current = at;
        self.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
        cx.notify();
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = self.settings(cx);
        self.fields.fill(&settings, window, cx);
        let slug = cx.replica().pulls.values().next().map(|pull| pull.slug.clone()).unwrap_or_default();
        let objectives = cx.ask(Query::Templates { slug });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::Templates(all)) = objectives.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.objectives = all.into_iter().filter(|objective| objective.builtin).collect();
                cx.notify();
            });
        })
        .detach();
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
                    // The memory part grows when the first numbers come. It pushes down the parts under it, so the part
                    // on the screen goes back to its top.
                    let grows = this.memory.is_none() && memory.is_some();
                    this.memory = memory;
                    let memory_at = Part::ALL.iter().position(|(part, _)| *part == Part::Memory).unwrap_or(0);
                    if grows && !this.in_texts && this.current >= memory_at {
                        this.go_to(Part::ALL[this.current].0, cx);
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
            News::Refused(_) => {
                self.wanted = None;
                self.settle_look(true, cx);
            }
            News::Touch(Touch::Shell) => {
                self.settle_look(false, cx);
                let now = &cx.replica().settings;
                if self.wanted.as_ref().is_some_and(|wanted| merged(wanted, now) == *now) {
                    self.wanted = None;
                }
                let settings = self.settings(cx);
                self.fields.fill(&settings, window, cx);
            }
            _ => return,
        }
        cx.notify();
    }

    fn settings(&self, cx: &App) -> Settings {
        let now = &cx.replica().settings;
        self.wanted.as_ref().map_or_else(|| now.clone(), |wanted| merged(wanted, now))
    }

    fn change(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let mut settings = self.settings(cx);
        change(&mut settings);
        self.menu = None;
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
        match event.keystroke.key.as_str() {
            "down" => self.list.scroll_by(px(60.)),
            "up" => self.list.scroll_by(px(-60.)),
            "pagedown" | "space" => self.list.scroll_by(window.viewport_size().height * 0.7),
            "pageup" => self.list.scroll_by(window.viewport_size().height * -0.7),
            "home" => self.list.scroll_to(ListOffset::default()),
            "end" => self.list.scroll_to_end(),
            _ => return,
        }
        self.current = self.list.logical_scroll_top().item_ix.min(Part::ALL.len() - 1);
        cx.stop_propagation();
        cx.notify();
    }

    fn toggle_menu(&mut self, menu: OpenMenu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) { None } else { Some(menu) };
        cx.notify();
    }

    fn close_menu(cx: &Context<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.menu = None;
                cx.notify();
            });
        }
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
        let wanted = Settings { text_size: 1.1, maintainer: Some(link(false, None)), ..Settings::default() };
        let merged = merged(&wanted, &now);
        assert!(merged.forge.has_token);
        assert_eq!(merged.text_size, 1.1);
        assert_eq!(merged.maintainer, Some(link(false, Some("t"))));
    }

    #[test]
    fn each_section_has_a_part() {
        let sections = [Section::Notifications, Section::Reviews, Section::Workspaces, Section::Maintainer];
        assert_eq!(sections.map(part_of), [Part::Notify, Part::Reviews, Part::Places, Part::Faults].map(Some));
    }
}
