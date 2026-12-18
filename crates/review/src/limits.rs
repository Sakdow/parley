use std::time::Duration;

pub const CONNECT: Duration = Duration::from_secs(5);
pub const READ: Duration = Duration::from_secs(15);
/// Gitea runs `git blame` and `git diff` for each comment of a review, so a long review takes seconds.
pub const WRITE: Duration = Duration::from_secs(60);
/// The pauses before the second and the third try of a read.
pub const RETRIES: [Duration; 2] = [Duration::from_millis(300), Duration::from_millis(1200)];
/// The largest page that Gitea returns by default.
pub const PAGE: usize = 50;
pub const MAX_PAGES: usize = 40;
pub const PARALLEL: usize = 6;
pub const MAX_ANSWER: usize = 30 * 1024 * 1024;
/// A file with more changed and context lines than this shows its counts only.
pub const MAX_FILE_LINES: usize = 20_000;
