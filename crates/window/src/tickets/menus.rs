//! The menus that change a ticket: its status, and the people on it. Each one reads its choices from the tracker.

use super::act;
use crate::client::Ask as _;
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Person, Query, Reply, Ticket, TicketEdit, TicketId, TicketMove, TicketPage, TicketStage};
use std::time::Duration;
use ui::prelude::*;

/// The people that a menu shows. The search finds the others.
const PEOPLE: usize = 8;
/// The user still writes during this time.
const TYPING: Duration = Duration::from_millis(200);

/// The menu closed.
pub struct Closed;

/// The user chose the person that the comment calls.
pub struct Called(pub Person);

enum Step {
    Asked,
    Moves(Vec<TicketMove>),
    /// The tracker asks for a resolution with this move.
    Resolution(TicketMove),
    Failed(String),
}

/// The statuses that the tracker offers from the current one.
pub struct StatusMenu {
    ticket: TicketId,
    step: Step,
    /// The place of the click. Without it, the menu opens under its parent.
    at: Option<Point<Pixels>>,
    focus: FocusHandle,
    _read: Task<()>,
}

impl EventEmitter<Closed> for StatusMenu {}

impl StatusMenu {
    /// `page` has the choices when a view read the ticket already.
    pub fn new(
        ticket: TicketId,
        page: Option<&TicketPage>,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let known = page.map(|page| page.moves.clone());
        let menu = cx.new(|cx| {
            let read = match known {
                Some(_) => Task::ready(()),
                None => {
                    let asked = cx.ask(Query::Ticket { ticket: ticket.clone() });
                    cx.spawn(async move |this, cx| {
                        let step = match asked.await {
                            Ok(Reply::Ticket(page)) => Step::Moves(page.moves),
                            Ok(_) => return,
                            Err(refusal) => Step::Failed(refusal.detail),
                        };
                        let _ = this.update(cx, |this: &mut Self, cx| {
                            this.step = step;
                            cx.notify();
                        });
                    })
                }
            };
            let step = known.map_or(Step::Asked, Step::Moves);
            Self { ticket, step, at, focus: cx.focus_handle(), _read: read }
        });
        menu.read(cx).focus.clone().focus(window, cx);
        menu
    }

    fn pick(&mut self, to: TicketMove, window: &mut Window, cx: &mut Context<Self>) {
        if !to.resolutions.is_empty() {
            self.step = Step::Resolution(to);
            return cx.notify();
        }
        self.write(to, None, window, cx);
    }

    fn write(&mut self, to: TicketMove, resolution: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ticket) = cx.replica().tickets.get(&self.ticket).cloned() {
            act::change(&ticket, TicketEdit::Move { to, resolution }, window, cx);
        }
        cx.emit(Closed);
    }

    fn moves(&self, menu: Menu, moves: &[TicketMove], cx: &mut Context<Self>) -> Menu {
        let Some(now) = cx.replica().tickets.get(&self.ticket).map(|ticket| ticket.status.clone()) else { return menu };
        let here = TicketMove { id: String::new(), to: now.clone(), resolutions: Vec::new() };
        let mut all: Vec<_> = moves.iter().filter(|to| to.to != now).chain([&here]).collect();
        all.sort_by_key(|to| (rank(to.to.stage), to.to != now));
        let mut stage = None;
        all.into_iter().fold(menu, |menu, to| {
            let (picked, is_now) = (to.clone(), to.to == now);
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| match is_now {
                true => cx.emit(Closed),
                false => this.pick(picked.clone(), window, cx),
            });
            let menu = menu.item(to.to.name.clone(), pick).lead(menu_dot(act::hue(to.to.stage, cx))).checked(is_now);
            let is_new = stage.replace(to.to.stage).is_some_and(|last| last != to.to.stage);
            if is_new { menu.apart() } else { menu }
        })
    }
}

impl Focusable for StatusMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for StatusMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = Menu::new("status-menu").width(250.).keyboard(&self.focus);
        let nothing = |_: &ClickEvent, _: &mut Window, _: &mut App| {};
        let menu = match &self.step {
            Step::Asked => {
                self.moves(menu.title("Status in Jira"), &[], cx).item("Reading Jira…", nothing).disabled(true)
            }
            Step::Failed(why) => {
                menu.title("Status in Jira").item("Jira does not answer", nothing).detail(why.clone()).disabled(true)
            }
            Step::Moves(moves) => {
                let title = match moves.is_empty() {
                    true => "Jira offers no other status",
                    false => "Status in Jira",
                };
                self.moves(menu.title(title), &moves.clone(), cx)
            }
            Step::Resolution(to) => {
                let menu = menu.title("Resolution, Jira asks for it");
                to.resolutions.iter().fold(menu, |menu, name| {
                    let (to, chosen) = (to.clone(), name.clone());
                    let pick = cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.write(to.clone(), Some(chosen.clone()), window, cx);
                    });
                    menu.item(name.clone(), pick)
                })
            }
        };
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |_, cx| cx.emit(Closed));
        };
        match self.at {
            Some(at) => floating_at(at, menu, close).into_any_element(),
            None => floating(Place::Below, menu, close).into_any_element(),
        }
    }
}

fn rank(stage: TicketStage) -> u8 {
    match stage {
        TicketStage::Todo => 0,
        TicketStage::Doing => 1,
        TicketStage::Done => 2,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Owner,
    Assignee,
    /// A person that a comment calls. The ticket does not change.
    Called,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Owner => "Owner",
            Self::Assignee => "Assignee",
            Self::Called => "Who to tell",
        }
    }

    pub fn of(self, ticket: &Ticket) -> Option<&Person> {
        match self {
            Self::Owner => ticket.owner.as_ref(),
            Self::Assignee => ticket.assignee.as_ref(),
            Self::Called => None,
        }
    }
}

/// The people that the tracker accepts on a ticket.
pub struct PeopleMenu {
    ticket: TicketId,
    role: Role,
    people: Option<Result<Vec<Person>, String>>,
    search: Entity<InputState>,
    _read: Task<()>,
    _typed: Subscription,
}

impl EventEmitter<Closed> for PeopleMenu {}
impl EventEmitter<Called> for PeopleMenu {}

impl PeopleMenu {
    pub fn new(ticket: TicketId, role: Role, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let menu = cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search people"));
            let typed =
                cx.subscribe_in(&search, window, |this: &mut Self, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => this.read(TYPING, cx),
                    // Without a word, the first row is nobody.
                    InputEvent::PressEnter { .. } if !this.search.read(cx).value().trim().is_empty() => {
                        if let Some(first) = this.shown(cx).into_iter().next() {
                            this.write(first, window, cx);
                        }
                    }
                    _ => {}
                });
            Self { ticket, role, people: None, search, _read: Task::ready(()), _typed: typed }
        });
        menu.update(cx, |menu, cx| {
            menu.read(Duration::ZERO, cx);
            menu.search.focus_handle(cx).focus(window, cx);
        });
        menu
    }

    /// The tracker searches the names, because it does not give all the people.
    fn read(&mut self, after: Duration, cx: &mut Context<Self>) {
        let (ticket, text) = (self.ticket.clone(), self.search.read(cx).value().trim().to_string());
        self._read = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let Ok(asked) = this.update(cx, |_, cx| cx.ask(Query::People { ticket, text })) else { return };
            let people = match asked.await {
                Ok(Reply::People(people)) => Ok(people),
                Ok(_) => return,
                Err(refusal) => Err(refusal.detail),
            };
            let _ = this.update(cx, |this, cx| {
                this.people = Some(people);
                cx.notify();
            });
        });
        cx.notify();
    }

    /// Nobody, then the user, then the others. `None` is nobody. A comment calls only the others.
    fn shown(&self, cx: &App) -> Vec<Option<Person>> {
        let text = self.search.read(cx).value().to_lowercase();
        let matches = |person: &&Person| text.split_whitespace().all(|word| person.name.to_lowercase().contains(word));
        let people =
            self.people.as_ref().and_then(|people| people.as_ref().ok()).map(Vec::as_slice).unwrap_or_default();
        let me = cx.replica().tracker_account();
        let is_field = self.role != Role::Called;
        let nobody = (is_field && text.trim().is_empty()).then_some(None);
        let first = me.filter(|me| is_field && (people.contains(me) || text.trim().is_empty())).filter(matches);
        let others = people.iter().filter(|person| Some(*person) != me).filter(matches);
        nobody.into_iter().chain(first.into_iter().chain(others).take(PEOPLE).cloned().map(Some)).collect()
    }

    fn write(&mut self, person: Option<Person>, window: &mut Window, cx: &mut Context<Self>) {
        let edit = match self.role {
            Role::Owner => TicketEdit::Owner(person.clone()),
            Role::Assignee => TicketEdit::Assignee(person.clone()),
            Role::Called => return person.into_iter().for_each(|person| cx.emit(Called(person))),
        };
        let ticket = cx.replica().tickets.get(&self.ticket).cloned();
        if let Some(ticket) = ticket.filter(|ticket| self.role.of(ticket) != person.as_ref()) {
            act::change(&ticket, edit, window, cx);
        }
        cx.emit(Closed);
    }
}

impl Render for PeopleMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.replica().tickets.get(&self.ticket).and_then(|ticket| self.role.of(ticket).cloned());
        let me = cx.replica().tracker_account().cloned();
        let rows = self.shown(cx).into_iter().enumerate().map(|(index, person)| {
            let name = act::name_of(person.as_ref(), person.is_some() && person == me);
            let (is_now, is_someone) = (person == now, person.is_some());
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| this.write(person.clone(), window, cx));
            PickRow::new(("person", index), name).face(is_someone).checked(is_now).on_click(pick).into_any_element()
        });
        let rows: Vec<_> = rows.collect();
        let note = match &self.people {
            None => Some("Reading Jira…".to_string()),
            Some(Err(why)) => Some(why.clone()),
            Some(Ok(_)) if rows.is_empty() => Some("Nobody has this name.".into()),
            Some(Ok(_)) => None,
        };
        let field = Field::new(&self.search, "Search people").icon(Icon::Search);
        let menu = pick_menu(self.role.name(), field, rows, note, cx);
        let this = cx.weak_entity();
        let place = if self.role == Role::Called { Place::Above } else { Place::Below };
        floating(place, menu, move |_, cx| {
            let _ = this.update(cx, |_, cx| cx.emit(Closed));
        })
    }
}
