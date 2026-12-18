//! TypeScript, JavaScript and the script block of Vue files.

mod imports;
mod jsonc;
mod names;
mod resolve;

pub use imports::{external_scripts, imports};
pub use names::names;
pub use resolve::Resolver;
