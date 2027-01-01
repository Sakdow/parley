//! The false tracker: its reads, its edits and its comments.

use crate::{Demo, FORGE, Later, scene};
use core_logic::{Effect, Fact};
use protocol::*;

impl Demo {
    /// The effects on the tickets. `None` when no fact follows at once.
    pub(super) fn run_tracker(&mut self, effect: Effect) -> Option<Fact> {
        let fails = self.twist.tracker_fails.as_ref().map(|refusal| refusal.detail.clone());
        match effect {
            Effect::StoreTrackerToken { token } => Some(Fact::TrackerTokenStored { present: !token.is_empty() }),
            Effect::PollTickets => {
                self.read_tickets();
                None
            }
            Effect::FindTicket { text } => {
                self.find_ticket(text);
                None
            }
            Effect::EditTicket { ticket, edit, before } => fails.map(|_| Fact::EditFailed { ticket, edit, before }),
            Effect::HoldComment { ticket, at } => {
                self.after(at.since(self.now), Later::Fact(Box::new(Fact::CommentDue { ticket })));
                None
            }
            Effect::SendComment { ticket, .. } => Some(Fact::CommentLeft { ticket, failure: fails }),
            _ => None,
        }
    }

    pub(crate) fn read_tickets(&mut self) {
        let read = TrackerRead {
            at: self.now + FORGE,
            tickets: self.state.tickets.len() as u32,
            refusal: self.twist.tracker_fails.clone(),
        };
        self.after(FORGE, Later::Live(Box::new(Live::TrackerRead(read))));
        self.after(FORGE, Later::Live(Box::new(self.teams_read())));
    }

    pub(crate) fn teams_read(&self) -> Live {
        Live::Teams(self.state.settings.tracker.teams.iter().map(|team| scene::team_read(team.id)).collect())
    }

    pub(crate) fn find_ticket(&mut self, text: String) {
        let key = text.rsplit('/').next().unwrap_or(&text).to_uppercase();
        let known = self.state.tickets.values().find(|ticket| ticket.key == key).map(|ticket| ticket.id.clone());
        let missing = || Refusal::new(RefusalCode::NotFound, format!("The tracker has no ticket {key}"));
        let found = match self.twist.tracker_fails.clone() {
            Some(refusal) => Err(refusal),
            None => known.ok_or_else(missing),
        };
        self.after(FORGE, Later::Live(Box::new(Live::TicketFound { text, found })));
    }
}
