//! What a review costs, in words.

use protocol::{Gauge, Limits};

/// From this part, the review can stop in the middle.
const SHORT: f32 = 90.;

/// The limit that the review fills first, if it is at `alert` percent or more.
pub fn high(limits: &Limits, alert: u32) -> Option<(&'static str, Gauge)> {
    let all = [("de 5 heures", limits.five_hours), ("de la semaine", limits.week)];
    let high = all.into_iter().filter_map(|(name, gauge)| Some((name, gauge?)));
    high.filter(|(_, gauge)| gauge.percent >= alert as f32).max_by(|a, b| a.1.percent.total_cmp(&b.1.percent))
}

/// Claude answers each objective in its own turn.
pub fn cost(gauge: Gauge, objectives: usize) -> String {
    match objectives {
        _ if gauge.percent >= SHORT => "La review peut s’arrêter avant la fin".into(),
        0 | 1 => "Un objectif prend un tour de Claude".into(),
        count => format!("{count} objectifs prennent {count} tours de Claude"),
    }
}

pub fn launch(objectives: usize) -> String {
    if objectives < 2 { "Lancer".into() } else { format!("Lancer {objectives} objectifs") }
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
        assert_eq!(name(&limits(80., 12.)), Some("de 5 heures"));
        assert_eq!(name(&limits(80., 91.)), Some("de la semaine"));
        assert_eq!(name(&Limits::default()), None);
        assert!(high(&limits(80., 91.), 95).is_none(), "the user wants to know it later");
    }

    #[test]
    fn the_cost_follows_the_number_of_objectives() {
        assert_eq!(cost(gauge(80.), 3), "3 objectifs prennent 3 tours de Claude");
        assert_eq!(cost(gauge(95.), 3), "La review peut s’arrêter avant la fin");
    }

    #[test]
    fn the_words_agree_with_the_number() {
        assert_eq!(launch(1), "Lancer");
        assert_eq!(launch(2), "Lancer 2 objectifs");
    }
}
