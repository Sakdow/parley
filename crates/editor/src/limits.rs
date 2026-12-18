//! Each limit of size and of duration of this crate.

use std::time::Duration;

/// A language server stops after this time without a use, if the window has none of its documents open.
pub const SERVER_IDLE: Duration = Duration::from_secs(10 * 60);
/// From the start of the process to the answer to `initialize`.
pub const SERVER_START: Duration = Duration::from_secs(60);
/// From the request to stop to the kill of the process.
pub const SERVER_STOP: Duration = Duration::from_secs(2);
/// A server that crashes this many times in `CRASH_WINDOW` stays down until the window of time ends.
pub const MAX_CRASHES: usize = 3;
pub const CRASH_WINDOW: Duration = Duration::from_secs(3 * 60);
pub const RESTART_DELAY: Duration = Duration::from_secs(1);

/// Hover, definition, completion, fixes and format.
pub const QUICK_QUERY: Duration = Duration::from_secs(10);
/// References, rename and symbols, which read the whole repository.
pub const SLOW_QUERY: Duration = Duration::from_secs(45);

pub const MAX_COMPLETIONS: usize = 200;
pub const MAX_PLACES: usize = 2000;
pub const MAX_SYMBOLS: usize = 200;
pub const MAX_PROBLEMS_PER_FILE: usize = 500;
pub const MAX_FIXES: usize = 20;
/// Documents that a query opened and that the window does not show.
pub const MAX_QUERY_DOCUMENTS: usize = 32;
pub const MAX_DOCUMENT_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_MESSAGE_BYTES: usize = 128 * 1024 * 1024;
/// A server that pulls diagnostics gets the question after this time without a key.
pub const PULL_DELAY: Duration = Duration::from_millis(150);
pub const PROGRESS_EVERY: Duration = Duration::from_millis(100);

pub const FORMAT: Duration = Duration::from_secs(15);
pub const INSTALL: Duration = Duration::from_secs(5 * 60);
/// The time that the engine keeps the Python environment of a project before it asks Poetry again.
pub const PYTHON_ENVIRONMENT: Duration = Duration::from_secs(5 * 60);

pub const TEST_OUTPUT_BYTES: usize = 256 * 1024;

/// A build happens before the first answer of some adapters.
pub const DEBUG_START: Duration = Duration::from_secs(120);
pub const DEBUG_REQUEST: Duration = Duration::from_secs(15);
/// An adapter that listens on a port says it in this time.
pub const DEBUG_LISTEN: Duration = Duration::from_secs(20);
pub const DEBUG_STOP: Duration = Duration::from_secs(3);
pub const DEBUG_STATE_EVERY: Duration = Duration::from_millis(50);
pub const DEBUG_OUTPUT_BYTES: usize = 64 * 1024;
pub const DEBUG_FRAMES: usize = 200;
pub const DEBUG_CHILDREN: usize = 200;
pub const DEBUG_VALUE_BYTES: usize = 2000;
