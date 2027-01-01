//! What a limit of the plan does to the work of Claude at a moment.

use crate::*;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// How long the end of a limit is news.
pub const LIMIT_NEWS: Duration = Duration::from_millis(3400);
/// The percentage of a limit that has nothing left.
const FULL: f32 = 100.;

/// The percentage that the user reads reached the one of the alert.
pub fn is_high(percent: f32, alert: u32) -> bool {
    percent.round_ties_even() >= alert as f32
}

/// The two limits that stop all the models of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanLimit {
    FiveHours,
    Week,
}

/// A limit with nothing left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reached {
    pub limit: PlanLimit,
    pub since: Timestamp,
    /// When the plan starts again. Claude Code does not always say it.
    #[serde(default)]
    pub ends_at: Option<Timestamp>,
    /// The credits of the account pay for the work until then.
    #[serde(default)]
    pub paid: bool,
}

impl Reached {
    fn is_over(&self, now: Timestamp) -> bool {
        self.ends_at.is_some_and(|end| end <= now)
    }

    /// The part of the time of the limit that is over, from 0 to 1.
    pub fn part(&self, now: Timestamp) -> f32 {
        let Some(end) = self.ends_at else { return 0. };
        let whole = end.since(self.since).as_secs_f32();
        if whole > 0. { (now.since(self.since).as_secs_f32() / whole).min(1.) } else { 1. }
    }
}

/// What the account pays after the plan. The amounts are in the smallest unit of the currency.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credits {
    /// Claude can use them.
    pub on: bool,
    /// This month.
    pub used: Option<u64>,
    /// For one month. Nothing if the account has no maximum.
    pub max: Option<u64>,
    /// The code of the currency, such as `EUR`. Empty if Claude Code does not say it.
    pub currency: String,
    pub decimals: u8,
}

impl Credits {
    pub fn can_pay(&self) -> bool {
        self.on && self.max.is_none_or(|max| self.used.unwrap_or_default() < max)
    }

    pub fn percent(&self) -> Option<f32> {
        let max = self.max.filter(|max| *max > 0)?;
        Some(self.used? as f32 / max as f32 * 100.)
    }
}

/// What the limits do to the work at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitState {
    /// Claude works on the plan.
    Open,
    /// Claude can do nothing before the end of the limit.
    Waits(Reached),
    /// The credits of the account pay until the end of the limit.
    Paid(Reached),
    /// The limit ended a moment ago.
    Back(Reached),
}

impl Limits {
    pub fn plan(&self, now: Timestamp) -> LimitState {
        let Some(reached) = self.reached else { return LimitState::Open };
        match reached.ends_at {
            Some(end) if now >= end + LIMIT_NEWS => LimitState::Open,
            Some(end) if now >= end => LimitState::Back(reached),
            _ if reached.paid => LimitState::Paid(reached),
            _ => LimitState::Waits(reached),
        }
    }

    /// When `plan` gives another state without a new reading.
    pub fn next_change(&self, now: Timestamp) -> Option<Timestamp> {
        let end = self.reached?.ends_at?;
        [end, end + LIMIT_NEWS].into_iter().find(|at| *at > now)
    }

    /// A limit at this moment. It is empty when it started again after the last reading.
    pub fn gauge(&self, limit: PlanLimit, now: Timestamp) -> Option<Gauge> {
        let known = match limit {
            PlanLimit::FiveHours => self.five_hours,
            PlanLimit::Week => self.week,
        };
        let reached = self.reached.filter(|reached| reached.limit == limit);
        // Claude Code can say that a limit has nothing left without its percentage.
        let gauge = known.or(reached.map(|reached| Gauge { percent: FULL, resets_at: reached.ends_at }))?;
        let ends = [gauge.resets_at, reached.and_then(|reached| reached.ends_at)];
        let is_over = ends.into_iter().flatten().any(|end| self.at < end && end <= now);
        Some(if is_over { Gauge { percent: 0., resets_at: None } } else { gauge })
    }

    /// A limit ended after the last reading, so its gauge is old.
    pub fn is_old(&self, now: Timestamp) -> bool {
        self.reached.is_some_and(|reached| reached.is_over(now) && !reached.is_over(self.at))
    }

    /// When Claude can work again, if Claude Code said it.
    pub fn waits_until(&self, now: Timestamp) -> Option<Timestamp> {
        match self.plan(now) {
            LimitState::Waits(reached) => reached.ends_at,
            _ => None,
        }
    }

    /// The limit that keeps a stopped thread from its work.
    pub fn holds(&self, status: &ThreadStatus, now: Timestamp) -> Option<Reached> {
        match self.plan(now) {
            LimitState::Waits(reached) if status.is_limited() => Some(reached),
            _ => None,
        }
    }

    /// The limit with nothing left in the gauges. Of two, the last one to end.
    pub fn full(&self) -> Option<Reached> {
        let paid = self.credits.as_ref().is_some_and(Credits::can_pay);
        [(PlanLimit::FiveHours, self.five_hours), (PlanLimit::Week, self.week)]
            .into_iter()
            .filter_map(|(limit, gauge)| Some((limit, gauge.filter(|gauge| gauge.percent >= FULL)?.resets_at)))
            .map(|(limit, ends_at)| Reached { limit, since: self.at, ends_at, paid })
            .filter(|reached| !reached.is_over(self.at))
            .max_by_key(|reached| reached.ends_at)
    }

    /// What this reading makes of the limit that `old` had. A limit that has room again before its time ends now.
    pub fn reached_after(&self, old: &Self) -> Option<Reached> {
        let Some(was) = old.reached else { return self.reached };
        match self.reached {
            Some(is) if !was.is_over(self.at) => {
                let can_pay = |limits: &Self| limits.credits.as_ref().map(Credits::can_pay);
                // Only an event says that the credits pay. The amounts say it when they changed.
                let is_same = can_pay(self).is_some() && can_pay(old).is_none_or(|old| can_pay(self) == Some(old));
                Some(Reached { since: was.since, paid: if is_same { was.paid } else { is.paid }, ..is })
            }
            Some(is) => Some(is),
            None if was.is_over(self.at) => Some(was),
            None => {
                let gauge = match was.limit {
                    PlanLimit::FiveHours => self.five_hours,
                    PlanLimit::Week => self.week,
                };
                let has_room = gauge.is_some_and(|gauge| gauge.percent.round() < FULL);
                Some(if has_room { Reached { ends_at: Some(self.at), ..was } } else { was })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gauge_is_high_as_soon_as_it_says_the_percentage_of_the_alert() {
        for percent in [74.4, 74.5, 74.6, 75., 75.4] {
            assert_eq!(is_high(percent, 75), format!("{percent:.0}") == "75", "{percent}");
        }
    }

    const END: Timestamp = Timestamp(100_000);

    fn gauge(percent: f32) -> Option<Gauge> {
        Some(Gauge { percent, resets_at: Some(END) })
    }

    fn full(at: i64) -> Limits {
        let limits = Limits { five_hours: gauge(100.), week: gauge(6.), at: Timestamp(at), ..Limits::default() };
        Limits { reached: limits.full(), ..limits }
    }

    fn credits(used: u64, max: Option<u64>) -> Option<Credits> {
        Some(Credits { on: true, used: Some(used), max, currency: "EUR".into(), decimals: 2 })
    }

    #[test]
    fn a_full_limit_waits_then_says_that_it_ended_then_opens() {
        let limits = full(0);
        let reached = limits.reached.unwrap();
        assert_eq!((reached.limit, reached.part(Timestamp(25_000))), (PlanLimit::FiveHours, 0.25));
        assert_eq!(limits.plan(Timestamp(99_999)), LimitState::Waits(reached));
        assert_eq!(limits.next_change(Timestamp(5)), Some(END));
        assert_eq!(limits.plan(END), LimitState::Back(reached));
        assert_eq!(limits.gauge(PlanLimit::FiveHours, END).unwrap().percent, 0., "the limit starts again from zero");
        assert_eq!(limits.next_change(END), Some(END + LIMIT_NEWS));
        assert_eq!(limits.plan(END + LIMIT_NEWS), LimitState::Open);
        assert_eq!(limits.next_change(END + LIMIT_NEWS), None);
        assert!(limits.is_old(END) && !limits.is_old(Timestamp(99_999)));
    }

    #[test]
    fn the_credits_pay_until_their_maximum() {
        for (credits, paid) in [
            (credits(1_240, Some(10_000)), true),
            (credits(1_240, None), true),
            (credits(10_000, Some(10_000)), false),
            (credits(1_240, None).map(|credits| Credits { on: false, ..credits }), false),
            (None, false),
        ] {
            let limits = Limits { credits, ..full(0) };
            assert_eq!(limits.full().unwrap().paid, paid, "{:?}", limits.credits);
        }
        assert_eq!(credits(1_240, Some(10_000)).unwrap().percent().unwrap().round(), 12.);
    }

    #[test]
    fn the_limit_that_ends_last_holds_the_work() {
        let later = Some(Timestamp(900_000));
        let limits = Limits { week: Some(Gauge { percent: 100., resets_at: later }), ..full(0) };
        let reached = limits.full().unwrap();
        assert_eq!((reached.limit, reached.ends_at), (PlanLimit::Week, later));
        assert_eq!(full(100_000).reached, None, "this one is over");
    }

    #[test]
    fn a_new_reading_keeps_the_start_of_the_wait_and_ends_it_when_there_is_room() {
        let old = full(0);
        assert_eq!(full(50_000).reached_after(&old).unwrap().since, Timestamp(0));
        let silent = Limits { at: Timestamp(50_000), ..Limits::default() };
        assert_eq!(silent.reached_after(&old), old.reached, "a reading without the gauge says nothing");
        let almost = Limits { five_hours: gauge(99.7), ..silent.clone() };
        assert_eq!(almost.reached_after(&old), old.reached);
        let room = Limits { five_hours: gauge(20.), ..silent };
        assert_eq!(room.reached_after(&old).unwrap().ends_at, Some(Timestamp(50_000)));
        let next = Limits { at: Timestamp(200_000), five_hours: gauge(1.), ..Limits::default() };
        assert_eq!(next.reached_after(&old), old.reached, "it ended at its own time");
    }

    #[test]
    fn the_amounts_do_not_say_that_the_credits_pay_when_claude_was_refused() {
        let refused = Reached { paid: false, ..full(0).reached.unwrap() };
        let paid = |old: Option<Credits>, new: Option<Credits>| {
            let old = Limits { reached: Some(refused), credits: old, ..full(0) };
            let new = Limits { credits: new, ..full(9) };
            Limits { reached: new.full(), ..new }.reached_after(&old).unwrap().paid
        };
        let (some, none) = (credits(1_240, Some(10_000)), credits(10_000, Some(10_000)));
        assert!(!paid(None, some.clone()) && !paid(some.clone(), some.clone()));
        assert!(paid(none, some), "the user gave more credits");
    }

    #[test]
    fn only_a_thread_that_the_limit_stopped_waits_for_its_end() {
        let limits = full(0);
        let failed = |reason: &str| ThreadStatus::Failed { reason: reason.into() };
        assert_eq!(limits.holds(&failed(LIMIT_REACHED), Timestamp(1)), limits.reached);
        assert_eq!(limits.holds(&failed("API Error: 529"), Timestamp(1)), None);
        assert_eq!(limits.holds(&failed(LIMIT_REACHED), END), None);
    }

    #[test]
    fn the_limits_of_a_program_that_knows_less_still_load() {
        let text = r#"{"five_hours":{"percent":20.0,"resets_at":null},"week":null,"others":[],"heavy":[],"at":7}"#;
        let limits: Limits = serde_json::from_str(text).unwrap();
        assert_eq!((limits.reached, limits.credits), (None, None));
    }
}
