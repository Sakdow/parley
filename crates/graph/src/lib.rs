//! Computes the map of a pull request without AI: the modules and their links before and after, the removed names that
//! other repositories still read, and the points to judge.
//!
//! - [`map`] compares two versions of a repository. Each version is a [`Source`].
//! - [`graph`] gives the modules and the links of one version.
//! - [`part`] says if a file is source code, a test, a document or something that nobody reviews.
//! - [`symbols`] gives the names of one file, and [`find_symbols`] the ones of a repository that hold a text.
//! - [`Cache`] keeps the imports of each file content. Give the same one to all the maps and save it with `serde`.

mod cache;
mod calls;
mod changes;
mod code;
mod deps;
mod go;
mod group;
mod head;
mod import;
mod levels;
mod links;
mod map;
mod node;
mod outline;
mod part;
mod path;
mod points;
mod python;
mod removed;
mod resolver;
mod risk;
mod route;
mod scan;
mod source;
mod sql;
mod structure;
mod symbols;
mod syntax;
mod weight;
mod words;

pub use cache::Cache;
pub use map::{DOCS, MAX_MODULES, MapInput, Options, Other, TESTS, graph, map};
pub use part::{Lang, Part, part};
pub use source::{Folder, Memory, Source};
pub use symbols::{find_symbols, symbols};
