//! Everything about the tickets of a tracker that is not a screen.
//!
//! - [`Tracker`] is what the app asks of a tracker, and [`Jira`] implements it. [`connect`] gives the one of an address.
//! - [`FullTicket`] is all that a tracker says about one ticket, with the name of each part that did not come.
//! - [`watch::Search`] says which tickets the user follows. [`watch::changed`] compares two reads.
//! - [`parse_link`] reads the link of a ticket, or its key. [`named_in`] finds the tickets that a text names.
//! - [`adf`] turns the documents of Jira into Markdown, and the Markdown of a comment into a document.

pub mod adf;
mod jira;
mod limits;
mod link;
mod token;
mod tracker;
pub mod watch;

pub use jira::{Jira, Timeouts};
pub use limits::FULL_READ;
pub use link::{TicketAt, named_in, parse_link};
pub use token::Token;
pub use tracker::{Address, Followed, FullTicket, LinkedPage, Tracker, TrackerError, connect, ticket_id};
