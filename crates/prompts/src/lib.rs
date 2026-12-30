//! All that the app writes to Claude and to Git in the name of the user. Each text is a file that the user can replace,
//! for all the repositories or for one.

mod catalog;
mod folder;
mod quote;
pub mod template;

pub use catalog::*;
pub use folder::{Error, Prompts};
pub use quote::{line, name, quote, safe};
pub use template::{Problem, ProblemKind, Values};
