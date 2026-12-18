//! The limits of size of this crate.

/// A file with more diff lines is cut: the counts stay and the hunks go.
pub const DIFF_FILE_LINES: u32 = 10_000;
pub const DIFF_FILE_BYTES: usize = 1024 * 1024;
/// After this number of lines in one diff, the next files are cut.
pub const DIFF_TOTAL_LINES: u32 = 100_000;

/// A larger file stays out of a checkpoint.
pub const CHECKPOINT_FILE_BYTES: u64 = 10 * 1024 * 1024;
/// The changed files of one checkpoint. The largest files stay out first.
pub const CHECKPOINT_TOTAL_BYTES: u64 = 500 * 1024 * 1024;

pub const SHOW_BYTES: u64 = 20 * 1024 * 1024;

/// The end of the output of a failed command that an error keeps.
pub const ERROR_OUTPUT_BYTES: usize = 32 * 1024;

/// How deep the discovery goes under a root.
pub const DISCOVER_DEPTH: u8 = 6;
/// How deep it goes inside a repository. A declared submodule is found at any depth.
pub const DISCOVER_NESTED_DEPTH: u8 = 2;
