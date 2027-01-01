use crate::{BoardSpec, Fault, SprintSpec, TicketSpec, workflow};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

const HOUR: i64 = 3_600_000;

/// A request that asked the server to change something. A search is not here.
#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    /// The name of the person.
    pub by: String,
    pub method: String,
    pub path: String,
    pub body: Value,
    /// 0 when the server did not answer.
    pub status: u16,
}

pub struct Comment {
    pub id: u64,
    pub author: String,
    pub body: Value,
    pub at: i64,
    /// Takes the place of the fields that the server writes.
    pub more: Value,
}

pub struct Change {
    pub id: u64,
    /// Empty for the work of a rule.
    pub author: String,
    pub field: String,
    pub from: String,
    pub to: String,
    pub at: i64,
}

pub struct Ticket {
    pub id: u64,
    pub spec: TicketSpec,
    pub status: &'static workflow::Status,
    pub resolution: Option<String>,
    pub created: i64,
    pub updated: i64,
    pub comments: Vec<Comment>,
    pub history: Vec<Change>,
}

impl Ticket {
    pub fn project(&self) -> &str {
        self.spec.key.split('-').next().unwrap_or_default()
    }
}

/// An error, as the server says it.
#[derive(Debug)]
pub struct Refused {
    pub status: u16,
    pub message: Option<String>,
    /// The field and what is wrong with it.
    pub field: Option<(String, String)>,
}

pub fn refused(status: u16, message: impl Into<String>) -> Refused {
    Refused { status, message: Some(message.into()), field: None }
}

pub fn on_field(field: &str, message: impl Into<String>) -> Refused {
    Refused { status: 400, message: None, field: Some((field.into(), message.into())) }
}

#[derive(Default)]
pub struct State {
    pub base_url: String,
    pub people: Vec<String>,
    pub sprints: Vec<SprintSpec>,
    pub boards: Vec<BoardSpec>,
    pub tickets: Vec<Ticket>,
    pub many_owners: bool,
    /// The name and the type of each custom field that a ticket has.
    pub fields: Vec<(String, String)>,
    /// The largest page of a list. `None` for the limit of the client.
    pub page: Option<usize>,
    pub revoked: Vec<String>,
    pub faults: Vec<Fault>,
    pub writes: Vec<Write>,
    pub requests: Vec<String>,
    clock: i64,
    last_id: u64,
}

impl State {
    /// Moves at each call, so two changes never have the same date.
    pub fn tick(&mut self) -> i64 {
        let real = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        self.clock = real.max(self.clock + 1);
        self.clock
    }

    fn id(&mut self) -> u64 {
        self.last_id += 1;
        10_000 + self.last_id
    }

    pub fn add_person(&mut self, name: &str) {
        if !name.is_empty() && !self.people.iter().any(|p| p == name) {
            self.people.push(name.into());
        }
    }

    fn add_fields(&mut self, spec: &TicketSpec) {
        for (name, kind, _) in &spec.fields {
            if !self.fields.iter().any(|(known, _)| known == name) {
                self.fields.push((name.clone(), kind.clone()));
            }
        }
    }

    /// Changes what a ticket says. The history does not know it.
    pub fn edit(&mut self, key: &str, edit: impl FnOnce(TicketSpec) -> TicketSpec) -> Result<(), Refused> {
        let ticket = self.find(key)?;
        let (ticket_id, spec) = (ticket.id, edit(ticket.spec.clone()));
        self.add_fields(&spec);
        let at = self.tick();
        if let Some(ticket) = self.tickets.iter_mut().find(|t| t.id == ticket_id) {
            (ticket.spec, ticket.updated) = (spec, at);
        }
        Ok(())
    }

    pub fn add(&mut self, spec: TicketSpec) {
        self.add_fields(&spec);
        let now = self.tick();
        let created = now - spec.age_hours * HOUR;
        let updated = now - spec.quiet_hours.unwrap_or(spec.age_hours) * HOUR;
        let authors = spec.comments.iter().map(|c| &c.0).chain(spec.changes.iter().map(|c| &c.0));
        let named = spec.assignee.iter().chain(&spec.reporter).chain(&spec.owners).chain(&spec.watchers).chain(authors);
        named.for_each(|name| self.add_person(name));

        // The comments and the changes share the time between the creation and the last change.
        let place = |index: usize, count: usize| created + (updated - created) * (index as i64 + 1) / count as i64;
        let count = spec.comments.len();
        let mut comments = Vec::new();
        for (index, (author, body, more)) in spec.comments.iter().cloned().enumerate() {
            comments.push(Comment { id: self.id(), author, body, at: place(index, count), more });
        }
        let count = spec.changes.len();
        let mut history = Vec::new();
        for (index, (author, field, from, to)) in spec.changes.iter().cloned().enumerate() {
            history.push(Change { id: self.id(), author, field, from, to, at: place(index, count) });
        }
        let status = workflow::status(&spec.status);
        let done = (status.category == "done").then(|| "Done".to_string());
        let resolution = spec.resolution.clone().or(done);
        let id = self.id();
        self.tickets.push(Ticket { id, spec, status, resolution, created, updated, comments, history });
    }

    pub fn find(&self, key: &str) -> Result<&Ticket, Refused> {
        let same = |t: &&Ticket| t.spec.key.eq_ignore_ascii_case(key) || t.id.to_string() == key;
        let missing = || refused(404, "Issue does not exist or you do not have permission to see it.");
        self.tickets.iter().find(same).ok_or_else(missing)
    }

    /// Changes one ticket. `edit` returns the old value and the new one. If they differ, the history gets a line.
    pub fn change(
        &mut self,
        key: &str,
        by: &str,
        field: &str,
        edit: impl FnOnce(&mut Ticket) -> (String, String),
    ) -> Result<(), Refused> {
        let ticket_id = self.find(key)?.id;
        let (at, id) = (self.tick(), self.id());
        if let Some(ticket) = self.tickets.iter_mut().find(|t| t.id == ticket_id) {
            let (from, to) = edit(ticket);
            if from != to {
                ticket.updated = at;
                ticket.history.push(Change { id, author: by.into(), field: field.into(), from, to, at });
            }
        }
        Ok(())
    }

    /// Returns the id of the comment.
    pub fn say(&mut self, key: &str, author: &str, body: Value, more: Value) -> Result<u64, Refused> {
        let ticket_id = self.find(key)?.id;
        self.add_person(author);
        let (at, id) = (self.tick(), self.id());
        if let Some(ticket) = self.tickets.iter_mut().find(|t| t.id == ticket_id) {
            ticket.updated = at;
            ticket.comments.push(Comment { id, author: author.into(), body, at, more });
        }
        Ok(id)
    }

    pub fn move_to(&mut self, key: &str, by: &str, name: &str, resolution: Option<String>) -> Result<(), Refused> {
        self.change(key, by, "status", |ticket| {
            let from = ticket.status.name;
            ticket.status = workflow::status(name);
            ticket.resolution = (ticket.status.category == "done").then(|| resolution.unwrap_or("Done".into()));
            (from.into(), ticket.status.name.into())
        })
    }
}
