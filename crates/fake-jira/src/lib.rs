//! A Jira Cloud server in memory, for tests and demonstrations.
//!
//! It answers the calls that the `tracker` crate makes, with the rules of the REST API v3: the search by token of page,
//! the workflow that offers only some moves, the documents that it refuses, the empty lists that a dead token gets. It
//! also answers the calls of the agile API that give the boards and their sprints.
//!
//! Start with [`FakeJira::builder`] or [`demo::builder`]. A test changes the state through the methods of
//! [`FakeJira`], asks for an error with [`Fault`] and reads what the server received with [`FakeJira::writes`].

pub mod demo;
mod document;
mod fault;
mod jql;
mod json;
mod query;
mod routes;
mod server;
mod spec;
mod state;
mod workflow;

pub use document::fault as document_fault;
pub use fault::{Effect, Fault};
pub use json::{OWNER, POINTS, SPRINT};
pub use server::{Builder, FakeJira, account, email, token};
pub use spec::{BoardSpec, SprintSpec, TicketSpec, only_role};
pub use state::Write;
