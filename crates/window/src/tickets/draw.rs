//! What the page of the tickets draws: its head, its groups, and why it is empty.

use super::{Line, Named, Step, TicketsPage, act, act::Said};
use crate::{
    client::Ask as _,
    go::{Section, Target, go},
    words,
};
use protocol::{Command, TicketId, TicketPlace, TicketStage};
use ui::prelude::*;

/// Claude can start on the ticket now.
pub fn starts(ticket: &TicketId, cx: &App) -> bool {
    let replica = cx.replica();
    let is_open = replica.tickets.get(ticket).is_some_and(|ticket| ticket.status.stage != TicketStage::Done);
    is_open && replica.work_on(ticket).is_none()
}

fn name_of(place: TicketPlace) -> &'static str {
    match place {
        TicketPlace::Yours => "Yours",
        TicketPlace::ThisSprint => "Free in this sprint",
        TicketPlace::NextSprint => "Free in the next sprint",
        TicketPlace::Backlog => "Free in the backlog",
        TicketPlace::Others => "Assigned to others",
        TicketPlace::Done => "Done",
    }
}

impl TicketsPage {
    pub(super) fn line(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.lines.get(index).cloned() {
            Some(Line::Head) => self.head().into_any_element(),
            Some(Line::Trouble) => self.trouble(cx),
            Some(Line::Group { place, count }) => self.group(place, count, cx),
            Some(Line::Row { ticket, said }) => self.row(&ticket, said, cx),
            Some(Line::Nothing) => board_none(self.nothing(cx)).into_any_element(),
            Some(Line::End) | None => board_end().into_any_element(),
        };
        board_line(line).into_any_element()
    }

    fn head(&self) -> impl IntoElement + use<> {
        let field = Field::new(&self.search, "Search Jira, or paste a link").icon(Icon::Search);
        board_head("Tickets", [] as [Div; 0]).child(board_search(field))
    }

    fn trouble(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((at, Some(refusal))) = &self.read else { return board_end().into_any_element() };
        let title = format!("The last read of Jira failed at {}.", words::time(*at, cx.zone()));
        let again = |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::CheckTickets);
        let card = NowCard::new("tracker-trouble", title).detail(refusal.detail.clone()).small().fails();
        let card = card.child(Button::new("read-again", "Check now").on_click(again)).child(
            Button::new("tracker-settings", "Settings").quiet().on_click(go(Target::Settings(Section::Tickets))),
        );
        board_note(card).into_any_element()
    }

    fn group(&self, place: TicketPlace, count: usize, cx: &mut Context<Self>) -> AnyElement {
        let title = board_title(name_of(place), Some(count), cx);
        if place != TicketPlace::Yours {
            return title.into_any_element();
        }
        let name = "Claude plans the new ones alone";
        let plans = cx.replica().settings.tracker.plan_new;
        let switch = Switch::new("plan-new", name, plans).on_toggle(|on, _, cx| {
            let mut settings = cx.settings().clone();
            settings.tracker.plan_new = on;
            cx.command(Command::UpdateSettings(settings.into()));
        });
        title.child(end_switch(name, switch, cx)).into_any_element()
    }

    fn row(&self, id: &TicketId, said: Said, cx: &mut Context<Self>) -> AnyElement {
        let Some(ticket) = cx.replica().tickets.get(id).cloned() else { return board_end().into_any_element() };
        let state = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| this.open_status(id.clone(), window, cx))
        };
        let menu = self.menu.as_ref().filter(|(open, ..)| open == id).map(|(_, menu, _)| menu.clone());
        let hue = act::hue(ticket.status.stage, cx);
        let row = TicketRow::new(
            format!("ticket-{}", ticket.key),
            act::mark(&ticket),
            ticket.title.clone(),
            ticket.status.name.clone(),
            hue,
        )
        .tag(ticket.is_urgent().then_some("High"))
        .says(said.line)
        .works(said.works)
        .waits(said.waits)
        .key(ticket.key.clone())
        .menu(menu)
        .selected(self.picked.as_ref() == Some(id))
        .on_state(state)
        .on_click(go(Target::Ticket(id.clone())));
        if !starts(id, cx) {
            return row.into_any_element();
        }
        let start = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| this.start(id.clone(), window, cx))
        };
        let name = SharedString::from(format!("start-{}", ticket.key));
        row.child(Button::new(name, "Start").tip("Start  Ctrl Enter").on_click(start)).into_any_element()
    }

    fn nothing(&self, cx: &mut Context<Self>) -> AnyElement {
        if let Some(named) = &self.named {
            return Self::named(named, cx);
        }
        let show_all = cx.listener(|this, _: &ClickEvent, window, cx| this.clear(window, cx));
        if !self.search.read(cx).value().trim().is_empty() {
            return Empty::new(Icon::Search, "No ticket has these words", "The search reads the key and the title.")
                .child(Button::new("show-all", "Show all").on_click(show_all))
                .into_any_element();
        }
        if !self.settled {
            return board_end().into_any_element();
        }
        if !cx.replica().settings.tracker.is_connected() {
            return Empty::new(Icon::Ticket, "Jira is not connected", "Your tickets show here with a token.")
                .child(
                    Button::new("connect", "Open Settings").primary().on_click(go(Target::Settings(Section::Tickets))),
                )
                .into_any_element();
        }
        let again = |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::CheckTickets);
        Empty::new(Icon::Ticket, "No ticket yet", "The tickets that you have in Jira show here.")
            .child(Button::new("check-tickets", "Check now").on_click(again))
            .child(Button::new("choose-projects", "Projects").quiet().on_click(go(Target::Settings(Section::Tickets))))
            .into_any_element()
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
