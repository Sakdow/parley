//! The words of a sprint: its dates, and the days that are left.

use crate::words;
use jiff::tz::TimeZone;
use protocol::{Sprint, SprintState, SprintTally, Timestamp};

/// Empty when the tracker gives no date.
pub fn dates(sprint: &Sprint, zone: &TimeZone) -> String {
    match (sprint.starts, sprint.ends) {
        (Some(starts), Some(ends)) => words::span(starts, ends, zone),
        (Some(starts), None) => format!("From {}", words::date(starts, zone)),
        (None, Some(ends)) => format!("To {}", words::date(ends, zone)),
        (None, None) => String::new(),
    }
}

/// The days that are left. A sprint can stay open in the tracker after its last day.
pub fn note(sprint: &Sprint, now: Timestamp, zone: &TimeZone) -> String {
    let left = |at: Timestamp| -words::days(now, at, zone);
    match (sprint.state, sprint.starts.map(left), sprint.ends.map(left)) {
        (SprintState::Active, _, Some(ends)) => match ends {
            0 => "Ends today".into(),
            -1 => "Ended yesterday, still open in Jira".into(),
            ..0 => format!("Ended {} days ago, still open in Jira", -ends),
            1.. => format!("{} left", words::count(ends.unsigned_abs() as usize, "day")),
        },
        (SprintState::Next, Some(starts), _) => match starts {
            ..0 => "Not started in Jira".into(),
            0 => "Starts today".into(),
            1 => "Starts tomorrow".into(),
            2.. => format!("Starts in {starts} days"),
        },
        (SprintState::Next, None, _) => "Not started".into(),
        (SprintState::Closed, ..) => "Closed".into(),
        (SprintState::Active, _, None) => String::new(),
    }
}

/// `Dec 23 to Jan 6, starts in 6 days`.
pub fn line(sprint: &Sprint, now: Timestamp, zone: &TimeZone) -> String {
    let (dates, note) = (dates(sprint, zone), note(sprint, now, zone));
    let mut letters = note.chars();
    let small = letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default();
    if dates.is_empty() { note } else { words::join([dates, small]) }
}

/// `9 finished, 6 in progress, 4 to do`.
pub fn tally(tally: SprintTally) -> String {
    let parts = [(tally.finished, "finished"), (tally.doing, "in progress"), (tally.todo, "to do")];
    words::join(parts.into_iter().filter(|(count, _)| *count > 0).map(|(count, name)| format!("{count} {name}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 3600 * 1000;
    /// The 8th of December 2025, at noon.
    const NOW: i64 = 1_765_195_200_000;

    fn sprint(state: SprintState, starts: Option<i64>, ends: Option<i64>) -> Sprint {
        let day = |days: Option<i64>| days.map(|days| Timestamp(NOW + days * DAY));
        Sprint { state, starts: day(starts), ends: day(ends), ..Sprint::named("Sprint 1") }
    }

    #[test]
    fn a_sprint_says_the_days_that_are_left() {
        let say = |sprint: &Sprint| note(sprint, Timestamp(NOW), &TimeZone::UTC);
        let open = |ends| say(&sprint(SprintState::Active, Some(-9), Some(ends)));
        assert_eq!([5, 1, 0].map(open), ["5 days left", "1 day left", "Ends today"]);
        let late = ["Ended yesterday, still open in Jira", "Ended 7 days ago, still open in Jira"];
        assert_eq!([-1, -7].map(open), late);
        let next = |starts| say(&sprint(SprintState::Next, Some(starts), None));
        assert_eq!([6, 1, 0].map(next), ["Starts in 6 days", "Starts tomorrow", "Starts today"]);
        assert_eq!(next(-2), "Not started in Jira");
        assert_eq!(say(&sprint(SprintState::Active, None, None)), "");
    }

    #[test]
    fn the_dates_name_a_month_once() {
        let say = |starts, ends| dates(&sprint(SprintState::Active, starts, ends), &TimeZone::UTC);
        assert_eq!(say(Some(0), Some(16)), "8 to 24 December");
        assert_eq!(say(Some(13), Some(31)), "21 December to 8 January");
        assert_eq!(say(None, Some(1)), "To 9 December");
        assert_eq!(say(None, None), "");
    }

    #[test]
    fn the_tally_leaves_the_zeros_out() {
        assert_eq!(tally(SprintTally { finished: 9, doing: 6, todo: 4 }), "9 finished, 6 in progress, 4 to do");
        assert_eq!(tally(SprintTally { finished: 0, doing: 0, todo: 4 }), "4 to do");
    }
}
