//! The limits of the database. Nothing in it can grow without one of them. The user sets the others in
//! [`protocol::Keep`].

use std::time::Duration;

const DAY: u64 = 24 * 3600;

pub const STEP_BYTES: usize = 64 * 1024;
/// The part of a long output that stays in the database.
pub const BLOB_HEAD_BYTES: usize = 4 * 1024;
pub const BLOB_BYTES: usize = 5 * 1024 * 1024;
/// An image that a tool gave back. Half an image shows nothing, so a larger one is not kept.
pub const IMAGE_BYTES: usize = 32 * 1024 * 1024;

pub const JOURNAL_ROWS: u64 = 10_000;
pub const JOURNAL_AGE: Duration = Duration::from_secs(DAY);
pub const RECEIPT_AGE: Duration = Duration::from_secs(DAY);

pub const PURGE_EVERY: Duration = Duration::from_secs(3600);
