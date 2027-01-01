use crate::{Token, jira::Jira, watch::Search};
use async_trait::async_trait;
use protocol::{
    Person, RefusalCode, Sprint, Ticket, TicketComment, TicketEdit, TicketEvent, TicketId, TicketPage, TicketRef,
    TicketStatus, TrackerBoard,
};
use std::sync::Arc;
use tokio::time::Instant;

pub type Result<T, E = TrackerError> = std::result::Result<T, E>;

/// Where the tracker is, and who asks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Address {
    /// The address of the site, such as `https://tracker.test`.
    pub url: String,
    /// The email of the account that made the token.
    pub email: String,
    /// The name or the id of the field that holds the owner. `None` if the tracker has no such field.
    pub owner_field: Option<String>,
}

/// The tracker at this address. The app speaks to Jira Cloud only, so the others need their own [`Tracker`].
pub fn connect(address: &Address, token: &Token) -> Result<Arc<dyn Tracker>> {
    Ok(Arc::new(Jira::new(address, token)?))
}

/// All that the tracker says about one ticket, for a reader who has nothing else. A part that did not come is `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct FullTicket {
    pub ticket: Ticket,
    /// The account of the user.
    pub me: Option<String>,
    /// The name and the Markdown of each field that has a value and no place in [`Ticket`].
    pub fields: Option<Vec<(String, String)>>,
    pub pages: Option<Vec<LinkedPage>>,
    /// The tickets of an epic. [`Ticket::children`] has the sub-tasks.
    pub under: Option<Vec<TicketRef>>,
    /// From the oldest.
    pub comments: Option<Vec<TicketComment>>,
    /// The parts that did not come, each one with its reason.
    pub missing: Vec<(String, String)>,
}

impl FullTicket {
    /// A ticket that the app read before, when the tracker does not give the one of now.
    pub fn known(ticket: Ticket) -> Self {
        let me = ticket.assignee.as_ref().filter(|_| ticket.mine).map(|me| me.id.clone());
        Self { ticket, me, fields: None, pages: None, under: None, comments: None, missing: Vec::new() }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Followed {
    /// The newest first. If the search is cut, the ones of the user and of the sprints come after.
    pub tickets: Vec<Ticket>,
    /// The search has more tickets than the app reads.
    pub is_cut: bool,
}

/// A page out of the tickets that a ticket links to, such as one of Confluence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedPage {
    /// In the words of the tracker, such as `mentioned in`. It can be empty.
    pub how: String,
    pub title: String,
    pub url: String,
    pub about: String,
}

/// What the app asks of a tracker. Reads try again by themselves, writes never do.
#[async_trait]
pub trait Tracker: Send + Sync {
    /// The address of the tracker, without the last slash.
    fn base(&self) -> &str;
    /// The user.
    async fn me(&self) -> Result<Person>;
    /// The local fields of each ticket are empty: [`crate::watch::changed`] fills them.
    async fn search(&self, search: &Search) -> Result<Followed>;
    /// The local fields are empty: [`crate::watch::merge`] fills them.
    async fn ticket(&self, key: &str) -> Result<Ticket>;
    /// The ticket with its comments, all its fields and its links. After `by`, what did not come is in
    /// [`FullTicket::missing`]. An error means that the ticket itself did not come.
    async fn full(&self, key: &str, by: Instant) -> Result<FullTicket>;
    /// The comments, the history and the moves that the tracker accepts now.
    async fn page(&self, key: &str) -> Result<TicketPage>;
    /// The changes of the fields, from the oldest.
    async fn history(&self, key: &str) -> Result<Vec<TicketEvent>>;
    /// The content of a file of a ticket. The token goes only to the address of the tracker.
    async fn file(&self, url: &str) -> Result<Vec<u8>>;
    /// The people who can have this ticket and whose name starts with `text`.
    async fn people(&self, key: &str, text: &str) -> Result<Vec<Person>>;
    /// The statuses of the tickets of a project, with each name one time.
    async fn statuses(&self, project: &str) -> Result<Vec<TicketStatus>>;
    /// The boards whose name has `text`, or the first ones without a text.
    async fn boards(&self, text: &str) -> Result<Vec<TrackerBoard>>;
    /// The open sprints of a board, then the first ones that did not start. `None` for a board that never has a sprint.
    async fn sprints(&self, board: u64) -> Result<Option<Vec<Sprint>>>;
    /// The tracker does not give the new ticket back: read it after.
    async fn edit(&self, key: &str, edit: &TicketEdit) -> Result<()>;
    /// `@[Name](account)` in the Markdown calls a person.
    async fn comment(&self, key: &str, markdown: &str) -> Result<TicketComment>;
}

/// The id of a ticket. The same address and the same key always give the same id, so a ticket that comes from the
/// search and from a pasted link is one object.
pub fn ticket_id(base: &str, key: &str) -> TicketId {
    let name = format!("{}/{key}", base.trim_end_matches('/')).to_lowercase();
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("tk_{hash:016x}").into()
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TrackerError {
    #[error("The tracker does not answer ({0}). Check the address and the network.")]
    Offline(String),
    /// Only for a write. The tracker can have done the work.
    #[error("The tracker did not confirm the request ({0}). Check the ticket before you try again.")]
    Unsure(String),
    #[error("The tracker refused the email or the token. Enter them again in the settings.")]
    Unauthorized,
    #[error("The tracker does not permit this to your account. {0}")]
    Forbidden(String),
    #[error("The tracker has no such ticket, or your account cannot read it.")]
    NotFound,
    #[error("The tracker has no such board, or your account cannot read it.")]
    NoBoard,
    #[error("The tracker refused the request: {0}")]
    Refused(String),
    #[error("The tracker answers from another address. Correct the address in the settings.")]
    Moved,
    #[error("The tracker failed with status {0}. Try again later.")]
    Broken(u16),
    #[error("The answer of the tracker is too large to read.")]
    TooLarge,
    #[error("The answer of the tracker is not readable ({0}). Check its address.")]
    Unreadable(String),
    #[error("{0}")]
    Invalid(String),
}

impl TrackerError {
    pub fn code(&self) -> RefusalCode {
        match self {
            Self::Offline(_) | Self::Unsure(_) => RefusalCode::Offline,
            Self::Unauthorized | Self::Forbidden(_) | Self::Moved => RefusalCode::NotConfigured,
            Self::NotFound | Self::NoBoard => RefusalCode::NotFound,
            Self::Invalid(_) => RefusalCode::Invalid,
            _ => RefusalCode::Failed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_id_depends_on_the_tracker_and_the_key_only() {
        let id = ticket_id("https://tracker.test", "SHOP-12");
        assert_eq!(id, ticket_id("https://Tracker.test/", "shop-12"));
        assert_ne!(id, ticket_id("https://tracker.test", "SHOP-13"));
        assert_ne!(id, ticket_id("https://other.test", "SHOP-12"));
        assert!(id.as_str().starts_with("tk_"));
    }
}
