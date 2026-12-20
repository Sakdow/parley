//! The engine as a real process: its socket, its database, its `claude` processes and its errors.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]
#![cfg(unix)]

mod app;
mod code;
mod config;
mod delivery;
mod failures;
mod maintain;
mod memory;
mod process;
mod release;
mod remote;
mod reviews;
mod rewind;
mod setup;
mod threads;
