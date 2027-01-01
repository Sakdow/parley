//! The limits of what the user writes. A window and the engine read the same ones.

/// The todos that the app keeps, done or not.
pub const TODOS: usize = 1_000;
/// In characters.
pub const TODO_TITLE: usize = 500;
/// In characters.
pub const TODO_TEXT: usize = 20_000;
/// A todo of one line above this length is a text without a title.
pub const TODO_LINE: usize = 90;
/// Where the search of a day in a line stops, in words.
pub const DAY_WORDS: usize = 200;
