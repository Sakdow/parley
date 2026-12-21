//! What a review costs and what it keeps, in words.

use crate::words;
use protocol::{Gauge, Limits};

/// From this part, the review can stop in the middle.
const SHORT: f32 = 90.;

/// The limit that the review fills first, if it is at `alert` percent or more.
pub fn high(limits: &Limits, alert: u32) -> Option<(&'static str, Gauge)> {
    let all = [("5-hour", limits.five_hours), ("Weekly", limits.week)];
    let high = all.into_iter().filter_map(|(name, gauge)| Some((name, gauge?)));
    high.filter(|(_, gauge)| gauge.percent >= alert as f32).max_by(|a, b| a.1.percent.total_cmp(&b.1.percent))
}

pub fn cost(gauge: Gauge) -> &'static str {
    if gauge.percent >= SHORT { "The review can stop before the end" } else { "A review is one long Claude turn" }
}

/// What leaves the review, under the button that starts it.
pub fn foot(fresh: bool, drafts: usize) -> String {
    match (fresh, drafts) {
        (false, _) => "Nothing goes to Gitea before you send".into(),
        (true, 0) => "Claude starts a new conversation. Sent messages stay".into(),
        (true, 1) => "1 draft of Claude goes. Sent messages stay".into(),
        (true, drafts) => format!("{} of Claude go. Sent messages stay", words::count(drafts, "draft")),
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
        let name = |limits: &Limits| high(limits, 75).map(|(name, _)| name);
        assert_eq!(name(&limits(74.9, 12.)), None);
        assert_eq!(name(&limits(80., 12.)), Some("5-hour"));
        assert_eq!(name(&limits(80., 91.)), Some("Weekly"));
        assert_eq!(name(&Limits::default()), None);
        assert!(high(&limits(80., 91.), 95).is_none(), "the user wants to know it later");
    }

    #[test]
    fn a_limit_near_its_end_can_stop_the_review() {
        assert_eq!(cost(gauge(80.)), "A review is one long Claude turn");
        assert_eq!(cost(gauge(95.)), "The review can stop before the end");
    }

    #[test]
    fn the_foot_says_what_a_start_from_scratch_drops() {
        assert_eq!(foot(false, 5), "Nothing goes to Gitea before you send");
        assert_eq!(foot(true, 0), "Claude starts a new conversation. Sent messages stay");
        assert_eq!(foot(true, 1), "1 draft of Claude goes. Sent messages stay");
        assert_eq!(foot(true, 5), "5 drafts of Claude go. Sent messages stay");
    }
}
