//! What the page of the tickets draws: its head with the tabs, the sprint of a team, the groups, and why it is empty.

use super::{Line, Named, Nothing, Row, Step, TicketsPage, act, sprint, teams};
use crate::{
    client::Ask as _,
    go::{Section, Target, go},
    words,
};
use protocol::{Command, RefusalCode, Sprint, TicketFilter, TicketGroup, TicketId, TicketStep, TicketTab, TrackerTeam};
use ui::prelude::*;

/// A longer name of a team is cut in its tab. The title of its groups has the whole name.
const TAB: usize = 22;

const FILTERS: [(TicketFilter, &str); 3] =
    [(TicketFilter::All, "All"), (TicketFilter::Yours, "Yours"), (TicketFilter::Unassigned, "Unassigned")];

/// Claude can start on the ticket now.
pub fn starts(ticket: &TicketId, cx: &App) -> bool {
    let replica = cx.replica();
    let is_open = replica.tickets.get(ticket).is_some_and(|ticket| !replica.is_over(ticket));
    is_open && replica.work_on(ticket).is_none()
}

/// A start from the list takes the ticket, so the one of another person asks for its page.
pub(super) fn offers_start(ticket: &TicketId, cx: &App) -> bool {
    let is_free = |id| cx.replica().tickets.get(id).is_some_and(|ticket| ticket.mine || ticket.assignee.is_none());
    is_free(ticket) && starts(ticket, cx)
}

fn name_of(group: &TicketGroup) -> String {
    match group {
        TicketGroup::Sprint { team: Some(team), sprint } => format!("{}, {}", team.name, sprint.name),
        TicketGroup::Sprint { team: None, sprint } => sprint.name.clone(),
        TicketGroup::NoSprint => "No sprint".into(),
        TicketGroup::Todo => "To do".into(),
        TicketGroup::Doing => "In progress".into(),
        TicketGroup::FreeNow => "Free in an open sprint".into(),
        TicketGroup::FreeNext => "Free in a next sprint".into(),
        TicketGroup::FreeLater => "Free in the backlog".into(),
        TicketGroup::Taken => "Assigned to others".into(),
        TicketGroup::Finished => "Finished".into(),
        TicketGroup::Found => "Found".into(),
    }
}

fn cut(name: &str) -> String {
    match name.char_indices().nth(TAB) {
        Some((end, _)) => format!("{}…", name[..end].trim_end()),
        None => name.into(),
    }
}

impl TicketsPage {
    pub(super) fn line(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.lines.get(index).cloned() {
            Some(Line::Head) => self.head(cx).into_any_element(),
            Some(Line::Trouble) => self.trouble(cx),
            Some(Line::Sprint) => self.sprint(cx),
            Some(Line::Squares) => self.squares(cx),
            Some(Line::Group { group, count }) => Self::group(index, &group, count, cx),
            Some(Line::Finished { count, open }) => {
                let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.shows_finished = Some(!open);
                    this.refresh(cx);
                });
                group_fold("finished", "Finished", count, open, toggle, cx).into_any_element()
            }
            Some(Line::Row(row)) => self.row(row, cx),
            Some(Line::Nothing(why)) => board_none(self.nothing(&why, cx)).into_any_element(),
            Some(Line::End) | None => board_end().into_any_element(),
        };
        board_line(line).into_any_element()
    }

    fn searches(&self, cx: &App) -> bool {
        !self.search.read(cx).value().trim().is_empty()
    }

    fn team(&self, id: u64, cx: &App) -> Option<TrackerTeam> {
        cx.replica().settings.tracker.teams.iter().find(|team| team.id == id).cloned()
    }

    fn head(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tracker = &cx.replica().settings.tracker;
        let (has_teams, is_connected) = (!tracker.teams.is_empty(), tracker.is_connected());
        let at = self.tabs.iter().position(|(tab, _)| *tab == self.tab).filter(|_| !self.searches(cx));
        let tabs =
            self.tabs.iter().fold(Segmented::new("tickets-tab", at.unwrap_or(usize::MAX)), |tabs, (tab, count)| {
                let name = match tab {
                    TicketTab::Mine => "Mine".into(),
                    TicketTab::Team(team) => self.team(*team, cx).map(|team| cut(&team.name)).unwrap_or_default(),
                    TicketTab::Others => "Others".into(),
                };
                tabs.counted(name, *count)
            });
        let this = cx.weak_entity();
        let tabs = tabs.on_pick(move |index, window, cx| {
            let _ = this.update(cx, |this, cx| {
                if let Some((tab, _)) = this.tabs.get(index) {
                    this.show(*tab, window, cx);
                }
            });
        });
        let find = cx.listener(|this, _: &ClickEvent, window, cx| this.find_team(window, cx));
        let button = match has_teams {
            true => Button::icon("follow-team", Icon::Plus, "Follow another team"),
            false => Button::new("follow-team", "Follow a team").before(Icon::Plus),
        };
        let menu = self.finds.as_ref().map(|(menu, _)| menu.clone());
        let button = button.quiet().opens(menu.is_some()).on_click(find);
        let button = is_connected.then(|| with_menu(button, menu));
        let field = Field::new(&self.search, "Search, or paste a link").icon(Icon::Search);
        tabs_head("Tickets", tabs, button, field)
    }

    fn trouble(&self, cx: &mut Context<Self>) -> AnyElement {
        let last = cx.replica().tracker_read.as_ref();
        let Some((at, refusal)) = last.and_then(|read| Some((read.at, read.refusal.as_ref()?))) else {
            return board_end().into_any_element();
        };
        let title = format!("The last read of Jira failed at {}.", words::time(at, cx.zone()));
        let card = NowCard::new("tracker-trouble", title).detail(refusal.detail.clone()).small().fails();
        let card = card.child(read_again()).child(
            Button::new("tracker-settings", "Settings").quiet().on_click(go(Target::Settings(Section::Tickets))),
        );
        board_note(card).into_any_element()
    }

    fn sprint(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(shown) = &self.shown else { return board_end().into_any_element() };
        let (now, zone) = (cx.now(), cx.zone().clone());
        let team = shown.team;
        let this = cx.weak_entity();
        let name = SprintName::new("sprint", shown.sprint.name.clone());
        let name = match shown.sprints.len() {
            0 | 1 => name,
            _ => name.menu(|menu| {
                shown.sprints.iter().fold(menu, |menu, sprint| {
                    let (this, to) = (this.clone(), sprint.clone());
                    let pick = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        let _ = this.update(cx, |this, cx| this.show_sprint(team, to.clone(), window, cx));
                    };
                    menu.item(sprint.name.clone(), pick)
                        .detail(sprint::line(sprint, now, &zone))
                        .checked(sprint.is(&shown.sprint))
                })
            }),
        };
        let at = FILTERS.iter().position(|(filter, _)| *filter == self.filter).unwrap_or_default();
        let filters =
            FILTERS.iter().fold(Segmented::new("ticket-filter", at).keeps_keyboard(), |filters, (filter, name)| {
                let count = shown.counts.iter().find(|(known, _)| known == filter).map_or(0, |(_, count)| *count);
                filters.counted(*name, count)
            });
        let this = cx.weak_entity();
        let filters = filters.on_pick(move |index, _, cx| {
            let Some((filter, _)) = FILTERS.get(index) else { return };
            let _ = this.update(cx, |this, cx| this.keep(*filter, cx));
        });
        let (dates, note) = (sprint::dates(&shown.sprint, &zone), sprint::note(&shown.sprint, now, &zone));
        sprint_bar(name, dates, note, cx).child(filters).into_any_element()
    }

    fn squares(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(shown) = &self.shown else { return board_end().into_any_element() };
        let c = cx.colors();
        let squares = shown.tickets.iter().map(|(_, step, name, away)| SprintSquare {
            name: name.clone(),
            color: match step {
                TicketStep::Finished => c.added,
                TicketStep::Doing => c.hues.blue,
                TicketStep::Todo => c.line_strong,
            },
            away: *away,
        });
        let this = cx.weak_entity();
        SprintSquares::new("sprint-ticket", sprint::tally(shown.tally))
            .squares(squares)
            .on_pick(move |index, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    let ticket = this.shown.as_ref().and_then(|shown| shown.tickets.get(index));
                    if let Some(ticket) = ticket.map(|(ticket, ..)| ticket.clone()) {
                        this.open(ticket, window, cx);
                    }
                });
            })
            .into_any_element()
    }

    fn group(index: usize, group: &TicketGroup, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let (note, see) = match group {
            TicketGroup::Sprint { team, sprint } => {
                let note = sprint::note(sprint, cx.now(), cx.zone());
                (note, team.as_ref().map(|team| (team.id, sprint.clone())))
            }
            _ => (String::new(), None),
        };
        let see = see.map(|(team, sprint)| {
            let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.show_sprint(team, sprint.clone(), window, cx);
            });
            text_link(("see-sprint", index), "See the sprint", None, cx).on_click(open)
        });
        ticket_group(name_of(group), count, note, see, cx).into_any_element()
    }

    fn row(&self, row: Row, cx: &mut Context<Self>) -> AnyElement {
        let Row { ticket: id, said, face, place } = row;
        let Some(ticket) = cx.replica().tickets.get(&id).cloned() else { return board_end().into_any_element() };
        let state = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| this.open_status(id.clone(), window, cx))
        };
        let menu = self.menu.as_ref().filter(|(open, ..)| *open == id).map(|(_, menu, _)| menu.clone());
        let hue = act::hue(ticket.status.stage, cx);
        let row = TicketRow::new(
            format!("ticket-{}", ticket.key),
            act::mark(&ticket),
            ticket.title.clone(),
            ticket.status.name.clone(),
            hue,
        )
        .tag(ticket.is_urgent().then_some("High"))
        .face(face)
        .says(said.line)
        .note(place)
        .works(said.works)
        .waits(said.waits)
        .key(ticket.key.clone())
        .menu(menu)
        .selected(self.picked.as_ref() == Some(&id))
        .on_state(state)
        .on_click(go(Target::Ticket(id.clone())));
        if !offers_start(&id, cx) {
            return row.into_any_element();
        }
        let start = cx.listener(move |this, _: &ClickEvent, window, cx| this.start(id.clone(), window, cx));
        let name = SharedString::from(format!("start-{}", ticket.key));
        row.child(Button::new(name, "Start").tip("Start  Ctrl Enter").on_click(start)).into_any_element()
    }

    fn nothing(&self, why: &Nothing, cx: &mut Context<Self>) -> AnyElement {
        if let Some(named) = &self.named {
            return Self::named(named, cx);
        }
        if *why == Nothing::Found {
            let show_all = cx.listener(|this, _: &ClickEvent, window, cx| this.clear(window, cx));
            let (title, detail) = match act::is_link(self.search.read(cx).value().trim()) {
                true => ("No ticket at this link", "It is not the page of a ticket of your Jira."),
                false => ("No ticket has these words", "The search reads the key, the title and the person."),
            };
            return Empty::new(Icon::Search, title, detail)
                .child(Button::new("show-all", "Show all").on_click(show_all))
                .into_any_element();
        }
        if !self.settled {
            return board_end().into_any_element();
        }
        if !cx.replica().settings.tracker.is_connected() {
            return calm_none("tickets-none", "Jira is not connected", "Your tickets show here with a token.")
                .child(
                    Button::new("connect", "Open Settings").primary().on_click(go(Target::Settings(Section::Tickets))),
                )
                .into_any_element();
        }
        match self.tab {
            TicketTab::Team(team) => self.no_sprint(team, why, cx),
            _ => self.none_is_yours(cx),
        }
    }

    fn none_is_yours(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(team) = cx.replica().settings.tracker.teams.first().cloned() else {
            let find = cx.listener(|this, _: &ClickEvent, window, cx| this.find_team(window, cx));
            return calm_none("tickets-none", "No ticket is yours", "Follow a team to see its sprint.")
                .child(Button::new("find-team", "Follow a team").on_click(find))
                .child(read_again().quiet())
                .into_any_element();
        };
        let see = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.show(TicketTab::Team(team.id), window, cx);
        });
        calm_none("tickets-none", "No ticket is yours", "The sprint of your team can have one for you.")
            .child(Button::new("see-team", "See the sprint").on_click(see))
            .child(read_again().quiet())
            .into_any_element()
    }

    /// Why the tab of a team has no row, and the ways out.
    fn no_sprint(&self, team: u64, why: &Nothing, cx: &mut Context<Self>) -> AnyElement {
        let none = |title: String, detail: &str| calm_none("sprint-none", title, detail.to_string());
        let look = |sprint: &Sprint, cx: &mut Context<Self>| {
            let (name, sprint) = (format!("Look in {}", cut(&sprint.name)), sprint.clone());
            let look = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.show_sprint(team, sprint.clone(), window, cx);
            });
            Button::new("look-next", name).on_click(look)
        };
        let leave = || {
            Button::new("leave-team", "Stop following").on_click(move |_, window, cx| {
                let mut teams = cx.settings().tracker.teams.iter().cloned().enumerate();
                let Some((place, known)) = teams.find(|(_, known)| known.id == team) else { return };
                teams::change(|tracker| tracker.leave_team(team), cx);
                teams::left(place, known, window, cx);
            })
        };
        let name = self.team(team, cx).map(|team| team.name).unwrap_or_default();
        let none = match why {
            Nothing::Unread => none(format!("Reading {name}…"), "Jira did not give its sprint yet.")
                .child(read_again())
                .child(leave().quiet()),
            Nothing::Refused(why) => {
                let title = match why.code {
                    RefusalCode::Offline => format!("Jira does not answer for {name}"),
                    _ => format!("Jira refuses {name}"),
                };
                none(title, &why.detail).child(read_again()).child(leave().quiet())
            }
            Nothing::NoSprints => {
                none(format!("{name} has no sprints"), "Its board is a Kanban board. Follow another board of the team.")
                    .child(leave())
            }
            Nothing::Between(Some(next)) => {
                let detail = format!("{}: {}.", next.name, sprint::line(next, cx.now(), cx.zone()));
                none("No sprint is open".into(), &detail).child(look(next, cx))
            }
            Nothing::Between(None) => {
                none("No sprint is open".into(), "The next one shows here when it starts in Jira.")
            }
            Nothing::Sprint(Some(other)) => none("This sprint is empty".into(), "").child(look(other, cx)),
            Nothing::Sprint(None) => none("This sprint is empty".into(), "Its tickets show here when Jira has them."),
            Nothing::Filter(filter, other) => {
                let all = cx.listener(|this, _: &ClickEvent, _, cx| this.keep(TicketFilter::All, cx));
                let title = match filter {
                    TicketFilter::Unassigned => "Every ticket of this sprint has someone",
                    _ => "You have no ticket in this sprint",
                };
                let look = other.as_ref().map(|other| {
                    let (name, other) = (format!("Look in {}", cut(&other.name)), other.clone());
                    let look = cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.chosen.insert(team, other.clone());
                        this.refresh(cx);
                    });
                    Button::new("look-next", name).on_click(look)
                });
                let all = Button::new("show-all", "Show all").on_click(all);
                let all = if look.is_some() { all.quiet() } else { all };
                none(title.into(), "").children(look).child(all)
            }
            Nothing::Found | Nothing::Tab => none(String::new(), ""),
        };
        none.into_any_element()
    }

    fn named(named: &Named, cx: &mut Context<Self>) -> AnyElement {
        let follow = cx.listener(|this, _: &ClickEvent, _, cx| this.follow(cx));
        let show_all = cx.listener(|this, _: &ClickEvent, window, cx| this.clear(window, cx));
        let (title, text, label) = match &named.step {
            Step::Offered => (format!("{} is not in your projects", named.key), "Jira can still have it.", "Read it"),
            Step::Asked => (format!("Reading {}", named.key), "Jira has the ticket.", "Read it"),
            Step::Failed(why) => (format!("{} did not open", named.key), why.as_str(), "Try again"),
        };
        let read = Button::new("read-ticket", label).key("Enter").busy(named.step == Step::Asked).on_click(follow);
        Empty::new(Icon::Ticket, title, text.to_string())
            .child(read)
            .child(Button::new("show-all", "Show all").quiet().on_click(show_all))
            .into_any_element()
    }
}

fn read_again() -> Button {
    Button::new("read-again", "Check now").on_click(|_, _, cx| cx.command(Command::CheckTickets))
}
