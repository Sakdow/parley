//! What a review costs and what it keeps, in words.

use crate::words;
use protocol::{Gauge, Limits};

/// From this part, the review can stop in the middle.
const SHORT: f32 = 90.;

/// The limit that the review fills first, if it is at `alert` percent or more.
fn high(limits: &Limits, alert: u32) -> Option<(&'static str, Gauge)> {
    let all = [("5-hour", limits.five_hours), ("Weekly", limits.week)];
    let high = all.into_iter().filter_map(|(name, gauge)| Some((name, gauge?)));
    high.filter(|(_, gauge)| gauge.percent >= alert as f32).max_by(|a, b| a.1.percent.total_cmp(&b.1.percent))
}

/// Nothing while the limits are low.
pub fn cost(limits: Option<&Limits>, alert: u32) -> Option<String> {
    let (name, gauge) = high(limits?, alert)?;
    let risk = if gauge.percent >= SHORT { ". The review can stop before the end" } else { "" };
    Some(format!("{name} limit at {:.0}%{risk}", gauge.percent))
}

/// What a start from scratch drops, under its name.
pub fn scratch(drafts: usize) -> String {
    match drafts {
        0 => "New conversation. The sent comments stay.".into(),
        1 => "New conversation. 1 comment of Claude goes, the sent ones stay.".into(),
        drafts => format!("New conversation. {} of Claude go, the sent ones stay.", words::count(drafts, "comment")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn gauge(percent: f32) -> Gauge {
        Gauge { percent, resets_at: None }
    }

    fn limits(five_hours: f32, week: f32) -> Limits {
        Limits { five_hours: Some(gauge(five_hours)), week: Some(gauge(week)), ..Default::default() }
    }

    #[test]
    fn only_a_high_limit_is_said_and_the_highest_wins() {
        let said = |limits: &Limits, alert| cost(Some(limits), alert);
        assert_eq!(said(&limits(74.9, 12.), 75), None);
        assert_eq!(said(&limits(80., 12.), 75).as_deref(), Some("5-hour limit at 80%"));
        assert_eq!(said(&Limits::default(), 75), None);
        assert_eq!(said(&limits(80., 91.), 95), None, "the user wants to know it later");
        let short = "Weekly limit at 91%. The review can stop before the end";
        assert_eq!(said(&limits(80., 91.), 75).as_deref(), Some(short));
    }

    #[test]
    fn a_start_from_scratch_says_what_it_drops() {
        assert_eq!(scratch(0), "New conversation. The sent comments stay.");
        assert_eq!(scratch(1), "New conversation. 1 comment of Claude goes, the sent ones stay.");
        assert_eq!(scratch(5), "New conversation. 5 comments of Claude go, the sent ones stay.");
    }
}
