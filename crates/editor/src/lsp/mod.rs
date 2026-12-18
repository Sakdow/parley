//! A client for language servers.
//!
//! [`Servers`] starts one server per repository root and per [`Kind`], at the first use. It stops a server that nobody
//! uses and starts a crashed server again. [`Event`] brings the problems and the states.
//!
//! A query works on a document that the window did not open: the text comes from the disk. A dropped query is
//! cancelled on the server. Names of files are relative to the repository, or absolute outside the repository.

mod convert;
mod program;
mod queries;
mod rpc;
mod servers;
mod session;

pub use program::Kind;
pub use queries::Symbol;
pub use servers::{Servers, Timing};

use crate::{Install, Root};
use protocol::Problem;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// All the problems of a file, from all its servers. Empty when the last problem goes away.
    Problems {
        root: Root,
        path: String,
        problems: Vec<Problem>,
    },
    State {
        root: Root,
        server: Kind,
        state: State,
    },
    Progress {
        root: Root,
        server: Kind,
        title: String,
        detail: String,
        percent: Option<u32>,
        done: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Starting,
    /// The server answers, but it still reads the repository.
    Loading,
    /// The warning is a fault of the project that limits the server, for example a broken manifest.
    Ready {
        warning: Option<String>,
    },
    Stopped,
    /// `restarts` is false if the server crashed too often, or if no open document needs it.
    Crashed {
        reason: String,
        restarts: bool,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No language server of the app reads `{0}`.")]
    NoLanguage(String),
    #[error("{} is not installed. Install it with `{}`.", .0.tool, .0.command.join(" "))]
    Missing(Box<Install>),
    #[error("The {} server cannot do this: {what}.", .server.name())]
    Unsupported { server: Kind, what: &'static str },
    #[error("The {} server still reads the repository. Try again in a moment.", .0.name())]
    NotReady(Kind),
    #[error("The {} server did not answer in time for this: {what}. Try again, or restart the server.", .server.name())]
    TimedOut { server: Kind, what: &'static str },
    #[error("The {} server stopped. {reason}", .server.name())]
    Down { server: Kind, reason: String },
    #[error("The {} server refused. {reason}", .server.name())]
    Refused { server: Kind, reason: String },
    #[error("{0:#}")]
    Other(#[from] anyhow::Error),
}
