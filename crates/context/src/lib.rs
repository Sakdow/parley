//! What Claude knows in a thread and in a folder: skills, rules and MCP servers, their weight and their cause.
//!
//! Synchronous code that works on files. The home folder is always a parameter.
//!
//! - [`inventory`] lists all that Claude Code can load for a set of repositories.
//! - [`Tracker`] receives the facts of one thread and gives its [`protocol::Equipment`].
//! - [`folder_context`] and [`marks`] show the rules of a folder and the folders that have a rule.
//! - [`profiles`] reads the agents that a repository shares.
//! - [`health::check`] finds the lines of the rules that are no longer true.
//! - [`rule`] shows, counts and writes a rule that the user accepts.

mod agents;
mod folder;
mod front;
mod glob;
pub mod health;
mod inventory;
mod markdown;
mod place;
pub mod rule;
mod settings;
mod skills;
mod sources;
#[cfg(test)]
mod testing;
mod tracker;
mod tree;
pub mod weight;

pub use agents::{agent_names, profiles};
pub use folder::{folder_context, marks};
pub use glob::Globs;
pub use inventory::{Inventory, KnownRule, inventory, inventory_of};
pub use skills::KnownSkill;
pub use tracker::{InstructionsLoaded, Session, SessionServer, Tracker, tools_of};
pub use tree::Tree;
