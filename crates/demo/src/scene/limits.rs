//! A limit of the plan has nothing left: Claude waits for its end, or the credits of the account pay, then it ends.

use super::{
    DAY, HOUR, MINUTE, ago,
    threads::{Script, repo, thread},
};
use crate::Demo;
use protocol::*;

/// The time before the end of the limit of 5 hours, from 14:17 to 16:20.
const LEFT: i64 = 2 * HOUR + 3 * MINUTE;
/// The amounts of the credits, in cents.
const PAID: u64 = 1_240;
const MOST: u64 = 10_000;
const NO_NETWORK: &str = "API Error: Unable to connect to API";

impl Demo {
    /// The limit of 5 hours stopped a thread, which goes on alone at its end.
    pub fn limited() -> Self {
        let mut demo = Self::new();
        demo.reach(PlanLimit::FiveHours, Some(LEFT), false);
        stopped(&mut demo, Some(LEFT));
        demo
    }

    /// The limit of the week, which ends two days later.
    pub fn week_limited() -> Self {
        let mut demo = Self::new();
        let left = 2 * DAY + 5 * HOUR + 43 * MINUTE;
        demo.reach(PlanLimit::Week, Some(left), false);
        stopped(&mut demo, Some(left));
        demo
    }

    /// Claude Code did not say when the limit ends, so nothing starts the thread again.
    pub fn limited_without_end() -> Self {
        let mut demo = Self::new();
        demo.reach(PlanLimit::FiveHours, None, false);
        stopped(&mut demo, None);
        demo
    }

    /// The limit ended and the app started the thread alone, without a network.
    pub fn tries_again() -> Self {
        let mut demo = Self::new();
        stopped(&mut demo, None).ask(Origin::You, "Continue.", MINUTE, Some(0)).fails(NO_NETWORK);
        demo.put(Change::Thread(Thread {
            status: ThreadStatus::Failed { reason: NO_NETWORK.into() },
            goes_on_at: Some(ago(-2 * MINUTE)),
            tries: 2,
            ..waiting()
        }));
        demo
    }

    /// The credits of the account pay until the end of the limit.
    pub fn paid() -> Self {
        let mut demo = Self::new();
        demo.reach(PlanLimit::FiveHours, Some(LEFT), true);
        demo
    }

    /// The limit ended a second ago, and the thread did not start again yet.
    pub fn limit_over() -> Self {
        let mut demo = Self::new();
        demo.reach(PlanLimit::FiveHours, Some(-1_000), false);
        stopped(&mut demo, Some(-1_000));
        demo
    }

    /// The credits paid until a second ago.
    pub fn back_on_plan() -> Self {
        let mut demo = Self::new();
        demo.reach(PlanLimit::FiveHours, Some(-1_000), true);
        demo
    }

    fn reach(&mut self, limit: PlanLimit, left: Option<i64>, paid: bool) {
        let ends_at = left.map(|left| ago(-left));
        let full = Some(Gauge { percent: 100., resets_at: ends_at });
        match limit {
            PlanLimit::FiveHours => self.limits.five_hours = full,
            PlanLimit::Week => self.limits.week = full,
        }
        self.limits.reached = Some(Reached { limit, since: ago(HOUR), ends_at, paid });
        self.limits.credits = Some(Credits {
            on: paid,
            used: paid.then_some(PAID),
            max: paid.then_some(MOST),
            currency: "EUR".into(),
            decimals: 2,
        });
    }
}

fn waiting() -> Thread {
    thread("th_limit", "Names of the tables", vec![repo("repo_nodes")], HOUR)
}

fn stopped(demo: &mut Demo, left: Option<i64>) -> Script<'_> {
    let thread = Thread {
        status: ThreadStatus::Failed { reason: LIMIT_REACHED.into() },
        goes_on_at: left.map(|left| ago(-left)),
        ..waiting()
    };
    let mut script = Script::new(demo, thread);
    script
        .ask(Origin::You, "Give the same style of name to all the tables.", HOUR + 9 * MINUTE, Some(HOUR))
        .tool("Read", ToolVerb::Read, "search/db.ts", "214 lines")
        .say("Three tables have a name in the singular. I change them one at a time, with their queries.")
        .fails(LIMIT_REACHED);
    script
}
