//! One `claude` process for a thread, and its stream as typed events.
//!
//! [`Session::start`] takes a [`Launch`] and returns the session with a channel of [`Event`]. The session sends the
//! messages, stops the turn, answers the permissions and reads the limits. [`ask`] sends one message and gives the
//! answer. [`find_binary`] finds the program and checks its version. [`past_sessions`] lists the conversations that
//! Claude Code keeps on the disk.
//!
//! The stream has three stages. [`wire::decode`] reads a line without any state. [`track::Tracker`] adds what a line does
//! not say, such as the parent of a subagent. The session merges the live text and delivers the events.
//! `PROTOCOL.md` gives the messages as the program sends them.

mod ask;
mod coalesce;
mod event;
mod health;
mod history;
mod launch;
mod limits;
mod login;
mod process;
mod question;
mod session;
mod tool;
pub mod track;
pub mod wire;

pub use ask::{Unanswered, ask};
pub use coalesce::TEXT_EVERY;
pub use event::{BackgroundTask, Command, Event, Exited, MessageState, Permission, Ready, ToolEnd, ToolStart, TurnEnd};
pub use health::{MIN_VERSION, find_binary};
pub use history::past_sessions;
pub use launch::{Launch, WRITERS};
pub use limits::EXTRA_USAGE;
pub use login::sign_in;
pub use question::{ASK_TOOL, Question, answered, questions};
pub use session::{Answer, ContextUsage, Error, Image, Session, Stopped};
pub use tool::{APP_SERVER, describe_tool};
