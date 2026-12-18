//! A Gitea server in memory, for tests and demonstrations.
//!
//! It answers the calls that the `review` crate makes, with the rules of Gitea 1.25: the pages of at most 50 items, the
//! pending review that a half finished send leaves behind, the refusal to approve your own pull request.
//!
//! Start with [`FakeGitea::builder`] or [`demo::builder`]. A test changes the state through the methods of
//! [`FakeGitea`], asks for an error with [`Fault`] and reads what the server received with [`FakeGitea::writes`].

pub mod demo;
mod diff;
mod fault;
mod json;
mod paging;
mod routes;
mod server;
mod spec;
mod state;

pub use fault::{Effect, Fault};
pub use server::{Builder, FakeGitea, token};
pub use spec::{PullSpec, RemarkSpec};
pub use state::Write;
