//! The windows. They show the replica of the state and send commands to the engine.
//!
//! - [`client`] holds the replica and the connection. `cx.replica()`, `cx.command(..)` and `cx.ask(..)`
//!   are the only ways to the engine.
//! - [`go`] has the actions that open a page, a file or an overlay. A view never knows another view.
//! - [`shell`] is the root of each window: top bar, sidebar, page, panel and overlays.
//! - [`link`] gives the real engine, or the engine of the demo for the images, the scripts and the tests.
#![recursion_limit = "512"]

extern crate gpui_kit as gpui;

mod agents;
pub mod client;
mod crew;
mod faults;
pub mod go;
mod health;
pub mod keys;
mod limits;
mod lines;
pub mod link;
pub mod memory;
mod meter;
mod models;
mod notices;
mod overlays;
mod panel;
mod questions;
mod reviews;
pub mod screens;
mod settings;
mod setup;
mod shell;
mod sidebar;
mod sign;
mod slow;
pub mod startup;
mod team;
mod texts;
mod thread;
mod tickets;
mod toasts;
mod todo;
mod top_bar;
mod update;
pub mod warm;
mod welcome;
pub mod words;
mod work;

pub use keys::bind as bind_keys;
pub use shell::{MIN_SIZE, Page, Shell, open_window};
pub use thread::composer::Pastes;
pub use update::open_new;
