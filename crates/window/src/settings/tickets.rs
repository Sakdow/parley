//! The tracker of the tickets: its address, the account, the teams that the user follows, and the statuses that end a
//! ticket.

use super::{
    SettingsPage,
    fields::Slot,
    row::{Group, Line, choice, group, switch},
};
use crate::{
    client::Ask as _,
    crew,
    tickets::{
        act, sprint_dates,
        teams::{self, Closed, Followed, TeamMenu},
    },
    words,
};
use protocol::{
    Command, Live, Query, Reply, Sprint, SprintState, TeamState, TicketStage, TicketStatus, Timestamp, TrackerRead,
    TrackerSettings, TrackerTeam, WorkMoves,
};
use std::{collections::BTreeSet, rc::Rc};
use ui::prelude::*;

const POLLS: [(u32, &str); 3] = [(60, "Every minute"), (120, "Every 2 minutes"), (600, "Every 10 minutes")];

/// The name of the choice that changes no status.
const LEAVE: &str = "Leave it";
/// A tracker with more statuses first shows the ones that a ticket or a choice of the user has.
const STATUSES: usize = 16;

/// The time between two looks, when the settings file has another one than the menu.
fn every(secs: u32) -> String {
    match secs % 60 {
        0 => format!("Every {}", words::count(secs as usize / 60, "minute")),
        _ => format!("Every {secs} seconds"),
    }
}

/// The form of the token, and the last answer of the tracker.
#[derive(Default)]
pub struct Access {
    form: bool,
    /// The user changes the connection. A connection that works shows in one row.
    open: bool,
    checking: bool,
    /// The token changed at this time. An older answer is about the token of before.
    since: Option<Timestamp>,
    /// The names that the tracker gives.
    statuses: Vec<TicketStatus>,
    shows_all_statuses: bool,
    /// The open menu that finds a team.
    finds: Option<(Entity<TeamMenu>, [Subscription; 2])>,
}

impl Access {
    /// The next look at the page starts with the connection in one row.
    pub fn close(&mut self) {
        (self.open, self.form) = (false, false);
    }

    /// Says if the page has to draw again.
    pub fn hear(&mut self, live: &Live) -> bool {
        let is_read = matches!(live, Live::TrackerRead(_));
        self.checking &= !is_read;
        is_read
    }

    pub fn stop_checking(&mut self) {
        self.checking = false;
    }
}

/// The second click of a double click is on another team, because the first one moved the lines.
fn is_single(event: &ClickEvent) -> bool {
    event.click_count() < 2
}

impl SettingsPage {
    pub(super) fn tickets(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let plan = switch(
            "plan-new",
            "Claude writes its plan",
            "Then it waits for you",
            self.settings(cx).tracker.plan_new,
            self.set(|s, on| s.tracker.plan_new = on, cx),
        );
        let ends = self.ends(cx).map(|ends| group("Finished", [ends]));
        [group("Jira", self.jira(cx)), group("Your teams", self.teams(cx))]
            .into_iter()
            .chain(ends)
            .chain([
                group("When a ticket becomes yours", [plan, self.first_steps(cx)]),
                group("When Claude works on it", self.moves(cx)),
            ])
            .collect()
    }

    /// The steps that Start gives to a ticket.
    fn first_steps(&self, cx: &mut Context<Self>) -> Line {
        let crew = self.settings(cx).crew;
        let first = crew.first_list();
        let set = Rc::new(self.set(|s, id: String| s.crew.first = id, cx));
        let lists = crew.lists().into_iter().filter(|list| !list.steps.is_empty());
        let pick = Pick::new("ticket-list", first.name.clone(), |menu| {
            lists.fold(menu, |menu, list| {
                let (set, id) = (set.clone(), list.id.clone());
                let pick = move |_: &ClickEvent, window: &mut Window, cx: &mut App| set(id.clone(), window, cx);
                menu.item(list.name.clone(), pick).checked(list.id == first.id)
            })
        });
        let marks = step_marks(crew.planned(&first).iter().map(|step| crew::sign(step.model.sign)), cx);
        let control = setting_buttons([marks.into_any_element(), pick.into_any_element()]);
        Line::new("Its steps", "You can change them on each ticket").control(control)
    }

    fn jira(&self, cx: &mut Context<Self>) -> Vec<Line> {
        let settings = self.settings(cx);
        let tracker = settings.tracker.clone();
        let field = |slot: Slot| setting_field(Field::new(self.fields.get(slot), slot.name()));
        let line = |slot: Slot, name: &'static str, detail: &'static str| {
            Line::new(name, detail).wrong(self.wrong(slot)).control(field(slot))
        };
        let connected = tracker.is_connected();
        let connection = self.connection(&tracker, cx);
        let mut slots = [Slot::Tracker, Slot::Account, Slot::Projects, Slot::Query, Slot::Owner].into_iter();
        let is_wrong = slots.any(|slot| self.wrong(slot).is_some());
        let is_open = self.tracker.open || self.tracker.form || is_wrong || self.wanted(cx).is_some();
        if connected && !is_open {
            return vec![connection];
        }
        let fields = [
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
                tracker.poll_secs,
                every,
                self.set(|s, secs| s.tracker.poll_secs = secs, cx),
            )),
        ];
        match connected {
            true => std::iter::once(connection).chain(fields).collect(),
            false => fields.into_iter().chain([connection]).collect(),
        }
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

    /// The statuses of the tracker, one for each name. Without its answer, the ones of the known tickets.
    fn statuses(&self, cx: &App) -> Vec<TicketStatus> {
        let known = || cx.replica().tickets.values().map(|ticket| ticket.status.clone());
        let mut all = if self.tracker.statuses.is_empty() { known().collect() } else { self.tracker.statuses.clone() };
        let mut names = BTreeSet::new();
        all.retain(|status| names.insert(status.name.trim().to_lowercase()));
        all.sort_by_key(|status| status.stage);
        all
    }

    fn teams(&self, cx: &mut Context<Self>) -> Vec<Line> {
        let tracker = self.settings(cx).tracker;
        let rows = tracker.teams.iter().enumerate().map(|(index, team)| self.team(index, team, cx));
        let mut rows: Vec<_> = rows.collect();
        let find = cx.listener(|this, _: &ClickEvent, window, cx| this.find_team(window, cx));
        let menu = self.tracker.finds.as_ref().map(|(menu, _)| menu.clone());
        let (is_connected, is_full) = (tracker.is_connected(), tracker.is_full());
        let button = Button::new("add-team", "Add").selected(menu.is_some()).disabled(!is_connected || is_full);
        let name = if rows.is_empty() { "Follow a team" } else { "Another team" };
        let detail = match (is_connected, is_full) {
            (false, _) => "Jira gives the teams when it is connected".to_string(),
            (_, true) => format!("You follow {} teams at most", tracker.teams.len()),
            _ => "Its sprints get a tab in Tickets".into(),
        };
        rows.push(Line::new(name, detail).control(with_menu(button.on_click(find), menu)));
        rows
    }

    fn team(&self, index: usize, team: &TrackerTeam, cx: &mut Context<Self>) -> Line {
        let state = cx.replica().team_state(team.id);
        let open = |sprints: &[Sprint]| {
            let mut open = sprints.iter().filter(|sprint| sprint.state == SprintState::Active);
            let Some(first) = open.next() else { return "No open sprint".to_string() };
            let dates = sprint_dates(first, cx.zone());
            let more = match open.count() {
                0 => String::new(),
                more => format!("{more} more open"),
            };
            words::join([format!("{} is open", first.name), dates, more])
        };
        let (detail, wrong) = match state {
            TeamState::Unread => ("Not read yet".to_string(), None),
            TeamState::Refused(refusal) => (String::new(), Some(refusal.detail.clone())),
            TeamState::NoSprints => ("Its board has no sprints".into(), None),
            TeamState::Sprints(sprints) => (open(sprints), None),
        };
        let id = team.id;
        let own = cx.listener(move |this, event: &ClickEvent, _, cx| {
            if is_single(event) {
                this.change(|s| s.tracker.own_team(id), cx);
            }
        });
        let own = (index > 0).then(|| Button::new(("own-team", index), "Make it yours").quiet().on_click(own));
        let known = team.clone();
        let leave = cx.listener(move |this, event: &ClickEvent, window, cx| {
            if is_single(event) {
                this.change(|s| s.tracker.leave_team(id), cx);
                teams::left(index, known.clone(), window, cx);
            }
        });
        let leave = Button::new(("leave-team", index), "Stop following").on_click(leave);
        Line::new(team.name.clone(), detail)
            .tag((index == 0).then_some("Your team"))
            .wrong(wrong)
            .control(setting_buttons(own.into_iter().chain([leave])))
    }

    fn find_team(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let menu = TeamMenu::new(Place::BelowRight, false, window, cx);
        let heard = [
            cx.subscribe_in(&menu, window, |this, _, _: &Closed, window, cx| {
                this.tracker.finds = None;
                this.focus.focus(window, cx);
                cx.notify();
            }),
            cx.subscribe(&menu, |this, _, Followed(team): &Followed, cx| {
                this.change(|s| s.tracker.follow_team(team.clone()), cx);
            }),
        ];
        self.tracker.finds = Some((menu, heard));
        cx.notify();
    }

    /// The statuses that end a ticket, as chips. Without any status, the tracker did not answer yet.
    fn ends(&self, cx: &mut Context<Self>) -> Option<Line> {
        let all = self.statuses(cx);
        if all.is_empty() {
            return None;
        }
        let tracker = self.settings(cx).tracker;
        let tickets = &cx.replica().tickets;
        let there = tickets.values().filter(|ticket| ticket.mine && tracker.is_final(&ticket.status)).count();
        let is_known = |status: &TicketStatus| {
            tracker.is_final(status) || tickets.values().any(|ticket| ticket.status.name == status.name)
        };
        let is_whole = self.tracker.shows_all_statuses || all.len() <= STATUSES;
        let (shown, hidden): (Vec<_>, Vec<_>) = all.into_iter().partition(|status| is_whole || is_known(status));
        let chips = shown.into_iter().enumerate().map(|(index, status)| {
            let on = tracker.is_final(&status);
            let stage = match (on, status.stage) {
                (true, _) => TicketStage::Done,
                (false, TicketStage::Done) => TicketStage::Doing,
                (false, stage) => stage,
            };
            let (name, hue) = (status.name.clone(), act::hue(stage, cx));
            let turn = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.change(|s| s.tracker.set_final(&status, !on), cx);
            });
            StatusChip::new(("end-status", index), name, hue, on).on_click(turn).into_any_element()
        });
        let chips: Vec<_> = chips.collect();
        let more = (!hidden.is_empty()).then(|| {
            let show = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.tracker.shows_all_statuses = true;
                cx.notify();
            });
            Button::new("all-statuses", format!("{} more", hidden.len())).small().quiet().on_click(show)
        });
        let now = match there {
            0 => "None of yours is there now.".to_string(),
            1 => "One of yours is there now.".into(),
            there => format!("{there} of yours are there now."),
        };
        let detail = format!("Such a ticket goes to Finished. {now}");
        let chips = chips.into_iter().chain(more.map(IntoElement::into_any_element));
        Some(Line::new("Statuses that end a ticket", detail).child(setting_words(chips)))
    }

    pub(super) fn moves(&self, cx: &mut Context<Self>) -> Vec<Line> {
        type Slot = fn(&mut WorkMoves) -> &mut Option<String>;
        let moments: [(&'static str, &'static str, Slot); 3] = [
            ("move-start", "The work starts", |moves| &mut moves.start),
            ("move-open", "The PR opens", |moves| &mut moves.open),
            ("move-merged", "The PR is merged", |moves| &mut moves.merged),
        ];
        let names: Vec<String> = self.statuses(cx).into_iter().map(|status| status.name).collect();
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
            Line::new(name, "Status in Jira").control(pick)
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
        self.tracker.since = Some(cx.now());
        self.close_tracker_token(window, cx);
    }

    fn close_tracker_token(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields.get(Slot::TrackerToken).clone().update(cx, |field, cx| field.set_value("", window, cx));
        self.tracker.form = false;
        self.problem = None;
        cx.notify();
    }

    /// Who reads the tickets and what came last. The fields of the connection open under it.
    fn connection(&self, tracker: &TrackerSettings, cx: &mut Context<Self>) -> Line {
        let connected = tracker.is_connected();
        let check = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.tracker.checking = true;
            let sent = cx.command_result(Command::CheckTickets);
            cx.spawn(async move |this, cx| {
                if sent.await.is_err() {
                    let _ = this.update(cx, |this, cx| {
                        this.tracker.stop_checking();
                        cx.notify();
                    });
                }
            })
            .detach();
            cx.notify();
        });
        let check = Button::new("check-tracker", "Check now")
            .busy(self.tracker.checking && connected)
            .disabled(!connected)
            .on_click(check);
        let is_open = self.tracker.open;
        let change = connected.then(|| {
            let turn = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.close_tracker_token(window, cx);
                this.tracker.open = !is_open;
            });
            Button::new("change-tracker", if is_open { "Done" } else { "Change" }).quiet().on_click(turn)
        });
        let who = tracker.email.trim();
        let who = if who.is_empty() { String::new() } else { format!("{who}, ") };
        let line = |detail: String| Line::new("Connection", detail);
        let since = self.tracker.since;
        let last = cx.replica().tracker_read.as_ref();
        let line = match last.filter(|read| since.is_none_or(|since| read.at >= since)) {
            _ if !connected => line("The address and the token are missing".into()),
            None => line(format!("{who}reads your tickets now")),
            Some(TrackerRead { refusal: Some(refusal), .. }) => line(String::new()).wrong(Some(refusal.detail.clone())),
            Some(TrackerRead { at, tickets, .. }) => {
                let count = words::count(*tickets as usize, "ticket");
                line(format!("{who}{count} at {}", words::time(*at, cx.zone())))
            }
        };
        line.control(setting_buttons(change.into_iter().chain([check])))
    }
}
