//! Where an agent works: the page of its ticket, of its review or of its thread.

use crate::{client::Ask as _, go::Target, tickets::act as ticket, words};
use protocol::{Thread, ThreadKind};
use ui::prelude::*;

pub struct Place {
    pub mark: WorkMark,
    pub title: String,
    pub target: Target,
    /// The button that goes there.
    pub open: &'static str,
}

impl Place {
    pub fn of(thread: &Thread, cx: &App) -> Self {
        let replica = cx.replica();
        if let Some(shown) = replica.work_of(&thread.id).and_then(|work| replica.tickets.get(&work.ticket)) {
            return Self {
                mark: ticket::mark(shown),
                title: shown.title.clone(),
                target: Target::Ticket(shown.id.clone()),
                open: "Open the work",
            };
        }
        if let ThreadKind::Review { pull } = &thread.kind
            && let Some(pull) = replica.pulls.get(pull)
        {
            return Self {
                mark: WorkMark::review(pull.author.clone()),
                title: pull.title.clone(),
                target: Target::Review(pull.id.clone()),
                open: "Open the review",
            };
        }
        Self {
            mark: WorkMark::thread(),
            title: words::thread_title(thread),
            target: Target::Thread(thread.id.clone()),
            open: "Open the thread",
        }
    }
}
