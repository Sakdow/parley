//! The commits of a pull request, as the forge gives them.

use super::{HOUR, MINUTE};
use protocol::*;

/// The page shows this number of commits and counts the others.
const SHOWN: usize = 10;
const TITLES: [&str; 4] = [
    "test: a write that fails is not lost",
    "fix: wait before the next try",
    "refactor: one place for the limits",
    "docs: say what happens after three tries",
];

/// `more` commits come after the usual ones.
pub fn commits(pull: Option<&Pull>, more: u32) -> PullCommits {
    let Some(pull) = pull else { return PullCommits::default() };
    let all = (pull.commits.max(1) + more) as usize;
    let commit = |at: usize| PullCommit {
        sha: format!("{:07x}", u64::from(pull.number) * 7_919 + at as u64),
        title: match at / TITLES.len() {
            0 => TITLES[at].to_string(),
            round => format!("{}, part {}", TITLES[at % TITLES.len()], round + 1),
        },
        author: pull.author.clone(),
        at: Timestamp(pull.updated_at.0 - (all - at) as i64 * HOUR - 7 * MINUTE),
    };
    PullCommits { list: (all.saturating_sub(SHOWN)..all).map(commit).collect(), count: all as u32 }
}
