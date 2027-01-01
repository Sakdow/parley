//! A ticket of the tracker, such as Jira. The user changes its status, its owner and its assignee from the app, and
//! adds comments. The other fields are for reading.

use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub id: TicketId,
    /// The name of the ticket in the tracker, such as `SHOP-12`.
    pub key: String,
    pub url: String,
    pub title: String,
    /// The description, in Markdown.
    pub body: String,
    /// The type in the tracker, such as `Bug`.
    pub kind: String,
    pub status: TicketStatus,
    pub priority: Option<String>,
    /// The person who answers for the ticket. `None` also when the tracker has no such field.
    pub owner: Option<Person>,
    pub assignee: Option<Person>,
    pub reporter: Option<Person>,
    /// The user is the assignee.
    pub mine: bool,
    pub labels: Vec<String>,
    pub versions: Vec<String>,
    /// The estimate, as the tracker writes it.
    pub points: Option<String>,
    pub sprint: Option<Sprint>,
    pub due: Option<String>,
    pub resolution: Option<String>,
    pub parent: Option<TicketRef>,
    pub children: Vec<TicketRef>,
    pub links: Vec<TicketLink>,
    pub files: Vec<TicketFile>,
    pub comments: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// The user keeps it for later.
    #[serde(default)]
    pub later: bool,
    /// The user keeps it in the sidebar.
    #[serde(default)]
    pub pinned: bool,
    /// A comment that did not leave yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outbox: Option<HeldComment>,
}

/// A comment that the user can still cancel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldComment {
    pub text: String,
    pub send: SendState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketStatus {
    pub id: String,
    pub name: String,
    pub stage: TicketStage,
}

/// The three categories that each status of a tracker belongs to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketStage {
    #[default]
    Todo,
    Doing,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Person {
    /// The identifier of the account in the tracker.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sprint {
    /// `None` when the tracker does not say it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    pub name: String,
    pub state: SprintState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starts: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<Timestamp>,
}

impl Sprint {
    /// An open sprint without dates.
    pub fn named(name: impl Into<String>) -> Self {
        Self { id: None, name: name.into(), state: SprintState::Active, starts: None, ends: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SprintState {
    Active,
    Next,
    Closed,
}

/// Another ticket, as the ticket that names it shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketRef {
    pub key: String,
    pub title: String,
    pub status: TicketStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketLink {
    /// In the words of the tracker, such as `is blocked by`.
    pub how: String,
    pub ticket: TicketRef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketFile {
    pub name: String,
    pub bytes: u64,
    pub url: String,
}

/// What a page of a ticket reads when it opens.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TicketPage {
    /// From the oldest.
    pub comments: Vec<TicketComment>,
    /// From the oldest.
    pub events: Vec<TicketEvent>,
    /// The statuses that the tracker offers from the current one.
    pub moves: Vec<TicketMove>,
    /// What the page cannot show, such as `12 older comments not shown`.
    #[serde(default)]
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketComment {
    pub id: String,
    pub author: Person,
    pub mine: bool,
    /// In Markdown.
    pub body: String,
    pub at: Timestamp,
    /// The only people who can read it, such as `the role Developers`. `None` for everyone who sees the ticket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_for: Option<String>,
}

/// One change of one field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketEvent {
    pub author: Person,
    pub at: Timestamp,
    pub field: String,
    /// Empty when the field had no value.
    pub from: String,
    pub to: String,
}

/// A change of status that the tracker accepts now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketMove {
    pub id: String,
    pub to: TicketStatus,
    /// The resolutions that the tracker asks for with this move. Empty when it asks for none.
    pub resolutions: Vec<String>,
}

/// What the user changes in a ticket.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketEdit {
    Move { to: TicketMove, resolution: Option<String> },
    Owner(Option<Person>),
    Assignee(Option<Person>),
}
