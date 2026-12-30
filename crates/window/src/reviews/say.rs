//! What the list says about a pull request, and how it reads what the user types.

use crate::words;
use protocol::{Pull, Refusal, RefusalCode, Timestamp};

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;

/// `2 days`, `3 hours`, `5 weeks`
pub fn age(now: Timestamp, at: Timestamp) -> String {
    match now.since(at).as_secs() {
        secs @ 0..HOUR => words::count((secs / 60).max(1) as usize, "minute"),
        secs @ HOUR..DAY => words::count((secs / HOUR) as usize, "hour"),
        secs => match secs / DAY {
            days @ 0..14 => words::count(days as usize, "day"),
            days @ 14..60 => words::count((days / 7) as usize, "week"),
            days => words::count((days / 30) as usize, "month"),
        },
    }
}

/// A pasted link of a pull request: the repository and the number.
pub fn link(text: &str) -> Option<(String, u32)> {
    let (_, rest) = text.trim().split_once("://")?;
    let rest = rest.split(['?', '#']).next()?;
    let mut parts = rest.split('/').filter(|part| !part.is_empty()).skip(1);
    let (owner, repo) = (parts.next()?, parts.next()?);
    matches!(parts.next()?, "pulls" | "pull").then_some(())?;
    Some((format!("{owner}/{repo}"), parts.next()?.parse().ok()?))
}

/// A web address that is not the one of a pull request.
pub fn is_foreign(text: &str) -> bool {
    text.trim().contains("://") && link(text).is_none()
}

/// Each word is in the title, the repository, the number, the author or the branch.
pub fn matches(pull: &Pull, text: &str) -> bool {
    let about = format!("{} {} #{} {} {}", pull.title, pull.slug, pull.number, pull.author, pull.head.branch);
    let about = format!("{about} {}", pull.labels.join(" ")).to_lowercase();
    text.to_lowercase().split_whitespace().all(|word| about.contains(word))
}

/// Why a pasted link gave no pull request, and what the user can do.
pub fn bad_link(refusal: &Refusal) -> String {
    match refusal.code {
        RefusalCode::NotFound => "Not found on Gitea. Check the number, and that your token can see this repo.".into(),
        RefusalCode::Invalid => "This link is not on the Gitea of your settings.".into(),
        RefusalCode::NotConfigured => "Add the Gitea URL and token in Settings.".into(),
        RefusalCode::Offline => "Gitea does not answer. Retry in a moment.".into(),
        _ => words::join([words::refusal(refusal).0.to_string(), refusal.detail.clone()]),
    }
}

pub fn repo_name(slug: &str) -> &str {
    slug.rsplit('/').next().unwrap_or(slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Timestamp = Timestamp(1_000_000_000_000);

    fn ago(secs: u64) -> Timestamp {
        Timestamp(NOW.0 - secs as i64 * 1000)
    }

    #[test]
    fn ages_are_short() {
        let said = [5, 3 * HOUR, 26 * HOUR, 9 * DAY, 36 * DAY, 100 * DAY].map(|secs| age(NOW, ago(secs)));
        assert_eq!(said, ["1 minute", "3 hours", "1 day", "9 days", "5 weeks", "3 months"]);
    }

    #[test]
    fn reads_a_pasted_link() {
        let expected = Some(("atelier/pages".to_string(), 7));
        assert_eq!(link("https://git.atelier.test/atelier/pages/pulls/7"), expected);
        assert_eq!(link(" https://git.atelier.test/atelier/pages/pulls/7/files?w=1#line "), expected);
        assert_eq!(link("https://git.atelier.test/atelier/pages/issues/7"), None);
        assert_eq!(link("pages 7"), None);
        let foreign =
            ["https://git.atelier.test/atelier/pages/issues/7", "https://git.atelier.test/a/b/pulls/7", "pages"];
        assert_eq!(foreign.map(is_foreign), [true, false, false]);
    }
}
