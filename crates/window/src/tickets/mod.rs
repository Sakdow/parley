//! The tickets of the tracker, and the page of one ticket.

pub mod act;
mod body;
mod calls;
mod draw;
pub mod flow;
mod menus;
pub mod row;
mod sprint;
mod start;
pub mod step_form;
mod step_menu;
mod steps;
mod tabs;
pub mod teams;
mod view;

pub use draw::starts;
pub use sprint::dates as sprint_dates;
pub use steps::StepsView;
pub use view::TicketView;

use crate::{
    client::{Ask as _, News},
    go::{Go, Target},
};
use act::Said;
use gpui_kit::component::input::{InputEvent, InputState};
use menus::{Closed, StatusMenu};
use protocol::{
    Command, Live, Refusal, Sprint, SprintTally, TeamState, Ticket, TicketFilter, TicketGroup, TicketGroups, TicketId,
    TicketStep, TicketTab, WorkspaceId,
};
use std::{collections::HashMap, time::Duration};
use teams::{Followed, TeamMenu};
use ui::prelude::*;

/// A shorter wait shows nothing, so an empty page does not blink.
const PATIENCE: Duration = Duration::from_millis(300);
/// A link that arrives in one piece opens at once. The user does not type this much between two frames.
const PASTED: usize = 8;

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Head,
    /// The tracker did not answer.
    Trouble,
    /// The sprint of the tab, its dates and the filter.
    Sprint,
    /// One square for each ticket of the sprint.
    Squares,
    Group {
        group: TicketGroup,
        count: usize,
    },
    Finished {
        count: usize,
        open: bool,
    },
    Row(Row),
    Nothing(Nothing),
    End,
}

#[derive(Debug, Clone, PartialEq)]
struct Row {
    ticket: TicketId,
    said: Said,
    /// The person that has it.
    face: Option<String>,
    /// Its team and its sprint, when the list has the tickets of all the tabs.
    place: Option<String>,
}

/// Why the page has no row.
#[derive(Debug, Clone, PartialEq)]
enum Nothing {
    /// The search, or the ticket that the user names.
    Found,
    /// The tab has no ticket.
    Tab,
    Unread,
    Refused(Refusal),
    NoSprints,
    /// No sprint of the team is open. The next one can be known.
    Between(Option<Sprint>),
    /// The sprint has no ticket. The team can have another sprint.
    Sprint(Option<Sprint>),
    /// The filter keeps no ticket of the sprint. The team can have another sprint.
    Filter(TicketFilter, Option<Sprint>),
}

/// The sprint of the tab of a team.
struct Shown {
    team: u64,
    sprint: Sprint,
    /// All the sprints of the team.
    sprints: Vec<Sprint>,
    /// Each ticket, its square, and if the filter leaves it out.
    tickets: Vec<(TicketId, TicketStep, SharedString, bool)>,
    tally: SprintTally,
    counts: [(TicketFilter, usize); 3],
}

/// A ticket that the user names and that is not in the list.
#[derive(Debug, Clone, PartialEq)]
struct Named {
    key: String,
    /// What the engine reads: the link, or the key.
    text: String,
    step: Step,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Offered,
    Asked,
    Failed(String),
}

pub struct TicketsPage {
    workspace: Option<WorkspaceId>,
    search: Entity<InputState>,
    /// The size of the search at its last change.
    typed: usize,
    tab: TicketTab,
    /// The tabs of the page, with the tickets that are not over.
    tabs: Vec<(TicketTab, usize)>,
    /// The width of the head, for the tabs that have room.
    width: f32,
    filter: TicketFilter,
    /// The sprint that the user chose for a team. Without a choice, the tab shows the open one.
    chosen: HashMap<u64, Sprint>,
    shown: Option<Shown>,
    /// Without a choice, the finished tickets show when the page has no other ticket.
    shows_finished: Option<bool>,
    /// The team that the user just followed. Its tab opens when the settings have it.
    wanted: Option<u64>,
    lines: Vec<Line>,
    picked: Option<TicketId>,
    named: Option<Named>,
    /// The open menu of a status.
    menu: Option<(TicketId, Entity<StatusMenu>, Subscription)>,
    /// The open menu that finds a team.
    finds: Option<(Entity<TeamMenu>, [Subscription; 2])>,
    /// The engine had the time to send the tickets.
    settled: bool,
    list: ListState,
    focus: FocusHandle,
    _wait: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl TicketsPage {
    pub fn new(workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search, or paste a link"));
            let subscriptions = [
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => {
                        this.settled = true;
                        this.refresh(cx);
                    }
                    News::Board => this.refresh(cx),
                    News::Live(live) => this.heard(live, window, cx),
                    _ => {}
                }),
                cx.subscribe_in(&search, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.searched(window, cx);
                    }
                }),
            ];
            let mut this = Self {
                workspace,
                search,
                typed: 0,
                tab: TicketTab::default(),
                tabs: Vec::new(),
                width: 0.,
                filter: TicketFilter::default(),
                chosen: HashMap::new(),
                shown: None,
                shows_finished: None,
                wanted: None,
                lines: Vec::new(),
                picked: None,
                named: None,
                menu: None,
                finds: None,
                settled: false,
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                focus: cx.focus_handle(),
                _wait: cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PATIENCE).await;
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        this.settled = true;
                        this.refresh(cx);
                    });
                }),
                _subscriptions: subscriptions,
            };
            this.refresh(cx);
            this
        })
    }

    fn heard(&mut self, live: &Live, window: &mut Window, cx: &mut Context<Self>) {
        let Live::TicketFound { text, found } = live else { return };
        let is_asked = |named: &&mut Named| named.text == *text && named.step == Step::Asked;
        let Some(named) = self.named.as_mut().filter(is_asked) else { return };
        match found {
            Ok(ticket) => self.open(ticket.clone(), window, cx),
            Err(refusal) => {
                named.step = Step::Failed(refusal.detail.clone());
                cx.notify();
            }
        }
    }

    /// Another page takes the place of this one. The ticket that the user waits for does not open over it.
    pub fn rest(&mut self) {
        if let Some(named) = self.named.as_mut().filter(|named| named.step == Step::Asked) {
            named.step = Step::Offered;
        }
    }

    fn open(&mut self, ticket: TicketId, window: &mut Window, cx: &mut Context<Self>) {
        self.clear(window, cx);
        window.dispatch_action(Box::new(Go(Target::Ticket(ticket))), cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        (self.named, self.typed) = (None, 0);
        self.refresh(cx);
    }

    fn searched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_string();
        let is_pasted = act::is_link(&text) && text.len() > self.typed + PASTED;
        self.typed = text.len();
        self.picked = None;
        self.list.scroll_to(ListOffset::default());
        self.refresh(cx);
        if is_pasted {
            self.enter(window, cx);
        }
    }

    fn show(&mut self, tab: TicketTab, window: &mut Window, cx: &mut Context<Self>) {
        (self.tab, self.filter, self.shows_finished, self.picked) = (tab, TicketFilter::All, None, None);
        self.list.scroll_to(ListOffset::default());
        // The search looks in all the tabs, so a tab ends it.
        self.clear(window, cx);
    }

    fn show_sprint(&mut self, team: u64, sprint: Sprint, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen.insert(team, sprint);
        self.show(TicketTab::Team(team), window, cx);
    }

    fn keep(&mut self, filter: TicketFilter, cx: &mut Context<Self>) {
        (self.filter, self.shows_finished) = (filter, None);
        self.refresh(cx);
    }

    /// The tab that the user can see. The one of a team goes away with the team.
    fn settle_tab(&mut self, cx: &App) {
        let replica = cx.replica();
        self.tabs = replica.ticket_tabs();
        let has = |tab: TicketTab| self.tabs.iter().any(|(known, _)| *known == tab);
        if let Some(team) = self.wanted.take_if(|team| has(TicketTab::Team(*team))) {
            self.tab = TicketTab::Team(team);
        }
        if !has(self.tab) {
            (self.tab, self.filter) = (TicketTab::Mine, TicketFilter::All);
        }
    }

    /// The sprint of the tab, or why the team has none.
    fn sprint_of(&self, team: u64, cx: &App) -> Result<Shown, Nothing> {
        let replica = cx.replica();
        let sprints = match replica.team_state(team) {
            TeamState::Unread => return Err(Nothing::Unread),
            TeamState::Refused(refusal) => return Err(Nothing::Refused(refusal.clone())),
            TeamState::NoSprints => return Err(Nothing::NoSprints),
            TeamState::Sprints(sprints) => sprints,
        };
        let sprint = replica.sprint_of_team(team, self.chosen.get(&team));
        let sprint = sprint.ok_or_else(|| Nothing::Between(sprints.first().cloned()))?;
        let square = |(step, ticket): (TicketStep, &Ticket)| {
            let name = format!("{}, {}", ticket.key, ticket.title);
            (ticket.id.clone(), step, name.into(), !self.filter.keeps(ticket))
        };
        Ok(Shown {
            team,
            sprint: sprint.clone(),
            sprints: sprints.to_vec(),
            tickets: replica.tickets_of_sprint(sprint).into_iter().map(square).collect(),
            tally: replica.sprint_tally(sprint),
            counts: replica.sprint_counts(sprint),
        })
    }

    /// The groups of the open tab, and what the page says when they have no ticket.
    fn groups<'a>(&self, sprint: Option<&Result<Shown, Nothing>>, cx: &'a App) -> (TicketGroups<'a>, Nothing) {
        let replica = cx.replica();
        match (self.tab, sprint) {
            (_, Some(Ok(shown))) => {
                let other = shown.sprints.iter().find(|sprint| !sprint.is(&shown.sprint));
                let why = match self.filter {
                    _ if shown.tickets.is_empty() => Nothing::Sprint(other.cloned()),
                    filter => Nothing::Filter(filter, other.cloned()),
                };
                (replica.sprint_groups(&shown.sprint, self.filter), why)
            }
            (_, Some(Err(why))) => (Vec::new(), why.clone()),
            (TicketTab::Others, None) => (replica.other_tickets(), Nothing::Tab),
            (_, None) => (replica.tickets_of_user(), Nothing::Tab),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("tickets.rows").entered();
        self.settle_tab(cx);
        let text = self.search.read(cx).value().trim().to_string();
        let key = act::key_in(&text, cx.settings().tracker.url.as_deref());
        let mut lines = vec![Line::Head];
        if cx.replica().tracker_read.as_ref().is_some_and(|read| read.refusal.is_some()) {
            lines.push(Line::Trouble);
        }
        let sprint = match self.tab {
            TicketTab::Team(team) if text.is_empty() => Some(self.sprint_of(team, cx)),
            _ => None,
        };
        let (groups, why) = if text.is_empty() {
            self.groups(sprint.as_ref(), cx)
        } else {
            let keeps = |ticket: &Ticket| match &key {
                Some(key) => ticket.key == *key,
                None => ticket.has_words(&text),
            };
            (cx.replica().found_tickets(keeps), Nothing::Found)
        };
        self.shown = sprint.and_then(Result::ok);
        if let Some(shown) = &self.shown {
            lines.push(Line::Sprint);
            if !shown.tickets.is_empty() {
                lines.push(Line::Squares);
            }
        }
        let is_empty = groups.is_empty();
        let is_only = groups.len() == 1;
        for (group, tickets) in groups {
            let count = tickets.len();
            if group == TicketGroup::Finished {
                let open = self.shows_finished.unwrap_or(is_only);
                lines.push(Line::Finished { count, open });
                if !open {
                    continue;
                }
            } else {
                lines.push(Line::Group { group, count });
            }
            lines.extend(tickets.into_iter().map(|ticket| Line::Row(self.row_of(ticket, !text.is_empty(), cx))));
        }
        lines.push(if is_empty { Line::Nothing(why) } else { Line::End });
        let named = key.map(|key| (if act::is_link(&text) { text.clone() } else { key.clone() }, key));
        self.named = named.and_then(|(text, key)| match self.named.take() {
            // The ticket can come in the list before the answer that opens it.
            Some(named) if named.text == text && (is_empty || named.step == Step::Asked) => Some(named),
            _ => is_empty.then_some(Named { key, text, step: Step::Offered }),
        });
        crate::lines::put(&self.list, &mut self.lines, lines);
        let is_here = self.picked.as_ref().is_some_and(|picked| self.tickets().any(|ticket| ticket == picked));
        if !is_here {
            let first = self.tickets().next().cloned();
            self.picked = first.filter(|_| !text.is_empty());
        }
        cx.notify();
    }

    /// In the tab of a team, a row says who has the ticket. In the others, it says what the ticket misses.
    fn row_of(&self, ticket: &Ticket, is_found: bool, cx: &App) -> Row {
        let replica = cx.replica();
        let mut said = act::said(ticket, cx);
        let mut face = None;
        if replica.work_on(&ticket.id).is_none() {
            let names_all = is_found || matches!(self.tab, TicketTab::Team(_));
            match &ticket.assignee {
                Some(_) if ticket.mine && !names_all => {}
                Some(person) => {
                    let name = if ticket.mine { "You".to_string() } else { person.name.clone() };
                    (said.line, face) = (name.clone(), Some(name));
                }
                None if names_all => said.line = "Unassigned".into(),
                None => {}
            }
        }
        let place = is_found.then(|| match replica.team_of_ticket(ticket) {
            Some((team, sprint)) => Some(format!("{}, {}", team.name, sprint.name)),
            None => ticket.sprint.as_ref().map(|sprint| sprint.name.clone()),
        });
        Row { ticket: ticket.id.clone(), said, face, place: place.flatten() }
    }

    fn tickets(&self) -> impl Iterator<Item = &TicketId> {
        self.lines.iter().filter_map(|line| if let Line::Row(row) = line { Some(&row.ticket) } else { None })
    }

    /// Opens the chosen row, or reads the ticket that the user names.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (&self.picked, self.named.is_some()) {
            (Some(picked), _) => self.open(picked.clone(), window, cx),
            (None, true) => self.follow(cx),
            (None, false) => {}
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(named) = self.named.as_mut().filter(|named| named.step != Step::Asked) else { return };
        named.step = Step::Asked;
        let text = named.text.clone();
        let sent = cx.attempt(Command::WatchTicket { text: text.clone() });
        cx.spawn(async move |this, cx| {
            let Err(refusal) = sent.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(named) = this.named.as_mut().filter(|named| named.text == text) {
                    named.step = Step::Failed(refusal.detail);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn open_status(&mut self, ticket: TicketId, window: &mut Window, cx: &mut Context<Self>) {
        let menu = StatusMenu::new(ticket.clone(), None, None, window, cx);
        let closed = cx.subscribe_in(&menu, window, |this, _, _: &Closed, window, cx| {
            this.menu = None;
            this.focus.focus(window, cx);
            cx.notify();
        });
        self.menu = Some((ticket, menu, closed));
        cx.notify();
    }

    /// Opens the menu that finds a team, or closes it.
    fn find_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let menu = TeamMenu::new(Place::Below, true, window, cx);
        let heard = [
            cx.subscribe_in(&menu, window, |this, _, _: &Closed, window, cx| {
                this.finds = None;
                this.focus.focus(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&menu, window, |this, _, Followed(team): &Followed, window, cx| {
                teams::change(|tracker| tracker.follow_team(team.clone()), cx);
                this.wanted = Some(team.id);
                this.clear(window, cx);
            }),
        ];
        self.finds = Some((menu, heard));
        cx.notify();
    }

    fn start(&mut self, ticket: TicketId, window: &mut Window, cx: &mut Context<Self>) {
        row::start(&ticket, self.workspace.as_ref(), window, cx);
    }

    /// The arrows move in the list, also while the user searches. Enter opens the row.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let searches = self.search.focus_handle(cx).is_focused(window);
        if self.menu.is_some() || self.finds.is_some() || !(searches || self.focus.is_focused(window)) {
            return;
        }
        match (event.keystroke.key.as_str(), modifiers.modified()) {
            ("down", false) => self.step(1, cx),
            ("up", false) => self.step(-1, cx),
            ("enter", false) => self.enter(window, cx),
            ("enter", true) if modifiers.secondary(cx) => {
                let Some(ticket) = self.picked.clone().filter(|ticket| draw::offers_start(ticket, cx)) else { return };
                self.start(ticket, window, cx);
            }
            ("escape", false) if searches => {
                self.clear(window, cx);
                self.focus.focus(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let tickets: Vec<_> = self.tickets().cloned().collect();
        let here = self.picked.as_ref().and_then(|picked| tickets.iter().position(|ticket| ticket == picked));
        let next = here.map_or(0, |here| here.saturating_add_signed(by).min(tickets.len().saturating_sub(1)));
        self.picked = tickets.get(next).cloned();
        let is_picked = |line: &Line| matches!(line, Line::Row(row) if Some(&row.ticket) == self.picked.as_ref());
        if let Some(line) = self.lines.iter().position(is_picked) {
            // The head of the page comes back with its first row.
            self.list.scroll_to_reveal_item(if next == 0 { 0 } else { line });
        }
        cx.notify();
    }
}

impl Focusable for TicketsPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl Render for TicketsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.tickets").entered();
        let item = cx.processor(|this: &mut Self, index: usize, _, cx| this.line(index, cx));
        board_page("tickets", "Tickets", &self.focus, list(self.list.clone(), item).size_full())
            .capture_key_down(cx.listener(Self::key_down))
    }
}
