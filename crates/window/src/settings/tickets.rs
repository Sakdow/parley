//! The tracker of the tickets: its address, the account, and the tickets that the app reads.

use super::{
    SettingsPage,
    fields::Slot,
    row::{Line, choice, nearest, switch},
};
use crate::{client::Ask as _, words};
use protocol::{Command, Live, Query, Refusal, Reply, TicketStatus, Timestamp, WorkMoves};
use std::{collections::BTreeSet, rc::Rc};
use ui::prelude::*;

const POLLS: [(u32, &str); 3] = [(60, "Every minute"), (120, "Every 2 minutes"), (600, "Every 10 minutes")];

/// The name of the choice that changes no status.
const LEAVE: &str = "Leave it";

/// The form of the token, and the last answer of the tracker.
#[derive(Default)]
pub struct Access {
    form: bool,
    checking: bool,
    read: Option<(Timestamp, u32, Option<Refusal>)>,
    /// The names that the tracker gives.
    statuses: Vec<TicketStatus>,
}

impl Access {
    /// Says if the page has to draw again.
    pub fn hear(&mut self, live: &Live) -> bool {
        let Live::TrackerRead { at, tickets, refusal } = live else { return false };
        self.checking = false;
        self.read = Some((*at, *tickets, refusal.clone()));
        true
    }
}

impl SettingsPage {
    pub(super) fn tickets(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = self.settings(cx);
        let tracker = settings.tracker.clone();
        let field = |slot: Slot| setting_field(Field::new(self.fields.get(slot), slot.name()));
        let line = |slot: Slot, name: &'static str, detail: &'static str| {
            Line::new(name, detail).wrong(self.wrong(slot)).control(field(slot))
        };
        [
            line(Slot::Tracker, "Address", "Where the app reads your tickets"),
            line(Slot::Account, "Account", "The email that you use in Jira"),
            self.tracker_token_line(tracker.has_token, cx),
            Line::new("Projects", "Their free tickets show too. Without a project, only yours show")
                .wrong(self.wrong(Slot::Projects))
                .child(self.words(Slot::Projects, &tracker.projects, cx)),
            line(Slot::Query, Slot::Query.name(), "Keeps only the tickets of the projects that match"),
            line(Slot::Owner, Slot::Owner.name(), "The name of the field in Jira. Empty hides the owner"),
            Line::new("Check for changes", "Also when the window is closed").control(choice(
                "poll-tickets",
                &POLLS,
                nearest(&[60, 120, 600], tracker.poll_secs),
                self.set(|s, secs| s.tracker.poll_secs = secs, cx),
            )),
            self.check_line(tracker.is_connected(), cx),
            switch(
                "plan-new",
                "Plan the new tickets alone",
                "Claude writes the plan of each new ticket of yours, then waits",
                tracker.plan_new,
                self.set(|s, on| s.tracker.plan_new = on, cx),
            ),
        ]
        .map(IntoElement::into_any_element)
        .into()
    }

    pub(super) fn read_statuses(&mut self, cx: &mut Context<Self>) {
        if !self.settings(cx).tracker.is_connected() {
            return;
        }
        let answer = cx.ask(Query::Statuses);
        cx.spawn(async move |this, cx| {
            let Ok(Reply::Statuses(statuses)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.tracker.statuses = statuses;
                cx.notify();
            });
        })
        .detach();
    }

    /// The names of the tracker. Without its answer, the ones of the known tickets.
    fn status_names(&self, cx: &App) -> Vec<String> {
        if !self.tracker.statuses.is_empty() {
            return self.tracker.statuses.iter().map(|status| status.name.clone()).collect();
        }
        let known = cx.replica().tickets.values().map(|ticket| (ticket.status.stage, ticket.status.name.clone()));
        known.collect::<BTreeSet<_>>().into_iter().map(|(_, name)| name).collect()
    }

    pub(super) fn moves(&self, cx: &mut Context<Self>) -> Vec<Line> {
        type Slot = fn(&mut WorkMoves) -> &mut Option<String>;
        let moments: [(&'static str, &'static str, Slot); 3] = [
            ("move-start", "The work starts", |moves| &mut moves.start),
            ("move-open", "The PR opens", |moves| &mut moves.open),
            ("move-merged", "The PR is merged", |moves| &mut moves.merged),
        ];
        let names = self.status_names(cx);
        let mut now = self.settings(cx).tracker.moves;
        let line = |(id, name, slot): (&'static str, &'static str, Slot)| {
            let chosen = slot(&mut now).clone();
            let other = chosen.iter().filter(|chosen| !names.contains(chosen));
            let names: Vec<String> = names.iter().chain(other).cloned().collect();
            let set = Rc::new(self.set(move |s, to| *slot(&mut s.tracker.moves) = to, cx));
            let pick = Pick::new(id, chosen.clone().unwrap_or_else(|| LEAVE.into()), |menu| {
                let leave = set.clone();
                let menu = menu.item(LEAVE, move |_, window, cx| leave(None, window, cx)).checked(chosen.is_none());
                names.iter().fold(menu, |menu, name| {
                    let (set, to) = (set.clone(), name.clone());
                    menu.item(name.clone(), move |_, window, cx| set(Some(to.clone()), window, cx))
                        .checked(chosen.as_ref() == Some(name))
                })
            });
            Line::new(name, "").control(pick)
        };
        moments.map(line).into()
    }

    fn tracker_token_line(&self, has: bool, cx: &mut Context<Self>) -> Line {
        let open = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.tracker.form = true;
            this.fields.get(Slot::TrackerToken).focus_handle(cx).focus(window, cx);
            cx.notify();
        });
        let detail = match has {
            true => "Token in the keychain of the system",
            false => "Make an API token in your Atlassian account",
        };
        let line = Line::new("Access", detail);
        if !self.tracker.form {
            let name = if has { "Change token" } else { "Add token" };
            return line.control(Button::new("tracker-token", name).on_click(open));
        }
        let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save_tracker_token(window, cx));
        let remove = cx.listener(|this, _: &ClickEvent, window, cx| {
            cx.command(Command::SetTrackerToken { token: String::new() });
            this.close_tracker_token(window, cx);
        });
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| this.close_tracker_token(window, cx));
        let field = Field::new(self.fields.get(Slot::TrackerToken), Slot::TrackerToken.name());
        line.wrong(self.wrong(Slot::TrackerToken)).child(field_form(
            field,
            [
                Some(Button::new("save-tracker-token", "Save").on_click(save)),
                has.then(|| Button::new("remove-tracker-token", "Delete token").quiet().on_click(remove)),
                Some(Button::new("cancel-tracker-token", "Cancel").quiet().on_click(cancel)),
            ]
            .into_iter()
            .flatten(),
        ))
    }

    /// The token goes to the engine and leaves the memory of the page. The first read says if Jira accepts it.
    pub(super) fn save_tracker_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.fields.get(Slot::TrackerToken).read(cx).value().trim().to_string();
        if token.is_empty() {
            self.problem = Some((Slot::TrackerToken, "Paste a token first."));
            return cx.notify();
        }
        cx.command(Command::SetTrackerToken { token });
        self.tracker.read = None;
        self.close_tracker_token(window, cx);
    }

    fn close_tracker_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields.get(Slot::TrackerToken).clone().update(cx, |field, cx| field.set_value("", window, cx));
        self.tracker.form = false;
        self.problem = None;
        cx.notify();
    }

    fn check_line(&self, connected: bool, cx: &mut Context<Self>) -> Line {
        let check = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.tracker.checking = true;
            cx.command(Command::CheckTickets);
            cx.notify();
        });
        let button = Button::new("check-tracker", "Check now")
            .busy(self.tracker.checking && connected)
            .disabled(!connected)
            .on_click(check);
        let line = |detail: String| Line::new("Connection", detail);
        let line = match &self.tracker.read {
            _ if !connected => line("The address and the token are missing".into()),
            None => line("Reads your tickets now".into()),
            Some((at, tickets, None)) => {
                let count = words::count(*tickets as usize, "ticket");
                line(format!("Jira gave {count} at {}", words::time(*at, cx.zone())))
            }
            Some((_, _, Some(refusal))) => line(String::new()).wrong(Some(refusal.detail.clone())),
        };
        line.control(button)
    }
}
