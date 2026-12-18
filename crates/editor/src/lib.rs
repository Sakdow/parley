//! The intelligence of the code editor, on the engine side.
//!
//! - [`lsp::Servers`] starts the language servers, keeps their documents and answers hover, completion and more.
//! - [`format::format`] formats a text with the tool of the repository and never writes the file.
//! - [`tests::discover`] lists the tests of a file. [`tests::run`] runs one of them.
//! - [`debug::Debugger`] drives a debug adapter and sends a `protocol::DebugState` after each change.
//!
//! [`Toolbox`] finds the programs of all four. All positions start at 1 and columns count UTF-16 units.

pub mod debug;
pub mod edits;
pub mod format;
mod install;
mod language;
pub mod limits;
pub mod lsp;
mod position;
mod process;
mod project;
mod root;
pub mod tests;
mod toolbox;
mod wire;

pub use install::Install;
pub use language::Language;
pub use root::Root;
pub use toolbox::{Grouping, Toolbox};
