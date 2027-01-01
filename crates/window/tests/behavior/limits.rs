//! The limits of the plan: the gauges of the header, their panel, and a thread that waits for the end of a limit.

use crate::common::{ANSWER, EFFECT, command, dispatch, is_there, label, open, replica};
use protocol::{Command, Credits, Limits, Live, PlanLimit, Reached, ThreadStatus, Timestamp};
use stage::Stage;
use std::time::Duration;
use window::{
    client::Ask as _,
    go::{Open, Overlay},
};

fn header(stage: &mut Stage) -> String {
    label(stage, "limits").trim_start_matches("Claude Code limits, ").to_string()
}

/// The engine tells other limits.
fn tell(stage: &mut Stage, change: impl FnOnce(&mut Limits)) {
    stage.update(|cx| {
        let client = cx.client();
        client.update(cx, |client, cx| {
            let mut limits = client.replica.limits.clone().unwrap_or_default();
            change(&mut limits);
            client.replica.apply_live(&Live::Limits(limits));
            cx.notify();
        });
        cx.refresh_windows();
    });
    stage.wait(ANSWER);
}

#[test]
fn the_header_says_what_each_state_of_the_limits_does() {
    for (screen, text) in [
        ("limits", "5h 20%, Week 6%"),
        ("limits-high", "5h 86%, Week 6%"),
        ("limits-waits", "5h Back at 16:20, Week 6%"),
        ("limits-week", "5h 20%, Week Back on Saturday"),
        ("limits-paid", "5h, paid with credits, €12.40, Week 6%"),
        ("limits-over", "5h Limit reset, Week 6%"),
        ("limits-back", "5h Back on your plan, Week 6%"),
        ("chat-limited-silent", "5h Limit reached, Week 6%"),
    ] {
        assert_eq!(header(&mut open(screen)), text, "{screen}");
    }
}

#[test]
fn the_panel_says_what_happens_and_what_comes_next() {
    for (screen, text) in [
        ("limits-waits", "5-hour limit reached. Claude goes on at 16:20."),
        ("limits-week", "Weekly limit reached. Claude goes on Saturday at 20:00."),
        ("limits-paid", "Claude uses your credits. Your plan starts again at 16:20."),
        ("limits-over", "The limit is reset. 1 thread goes on."),
        ("limits-back", "Claude is back on your plan. Your credits stay at €12.40 this month."),
    ] {
        assert_eq!(label(&mut open(screen), "limits-state"), text, "{screen}");
    }
    assert!(!is_there(&mut open("limits"), "limits-state"), "without a limit, the panel has only the gauges");
}

#[test]
fn a_thread_that_waits_says_when_it_goes_on_and_the_user_can_stop_the_wait() {
    let mut stage = open("chat-limited");
    assert_eq!(label(&mut stage, ("ended", 0usize)), "Claude goes on at 16:20.");
    assert!(label(&mut stage, "thread-th_limit").contains("Back at 16:20"));
    assert!(!is_there(&mut stage, ("go-on", 0usize)), "a turn before the end only hits the limit again");
    stage.click(("stop-waiting", 0usize));
    stage.wait(EFFECT);
    assert_eq!(label(&mut stage, ("ended", 0usize)), "Your plan reached its limit. It starts again at 16:20.");
    assert!(!is_there(&mut stage, ("stop-waiting", 0usize)) && is_there(&mut stage, ("go-on", 0usize)));
    assert_eq!(replica(&mut stage, |replica| replica.threads[&"th_limit".into()].status.clone()), ThreadStatus::Idle);
}

#[test]
fn a_thread_without_the_time_of_the_end_keeps_its_button() {
    let mut stage = open("chat-limited-silent");
    assert_eq!(label(&mut stage, ("ended", 0usize)), "Your plan reached its limit.");
    stage.click(("go-on", 0usize));
    stage.wait(EFFECT);
    assert!(!is_there(&mut stage, ("go-on", 0usize)));
    let status = replica(&mut stage, |replica| replica.threads[&"th_limit".into()].status.clone());
    assert!(!status.is_limited(), "{status:?}");
}

#[test]
fn a_limit_that_ends_early_gives_the_button_back() {
    let mut stage = open("chat-limited");
    tell(&mut stage, |limits| limits.reached = None);
    assert!(is_there(&mut stage, ("go-on", 0usize)) && is_there(&mut stage, ("stop-waiting", 0usize)));
}

#[test]
fn the_header_follows_the_passage_to_the_credits_and_a_new_amount() {
    let mut stage = open("limits-high");
    let credits = |used| Credits { on: true, used, max: Some(5_000), currency: "USD".into(), decimals: 2 };
    let since = Timestamp(0);
    tell(&mut stage, |limits| {
        let ends_at = limits.five_hours.and_then(|gauge| gauge.resets_at);
        limits.reached = Some(Reached { limit: PlanLimit::FiveHours, since, ends_at, paid: true });
        limits.credits = Some(credits(None));
    });
    assert_eq!(header(&mut stage), "5h, paid with credits, Credits, Week 6%", "the amount comes later");
    assert!(label(&mut stage, "limits-state").starts_with("Claude uses your credits"), "the open panel follows");
    tell(&mut stage, |limits| limits.credits = Some(credits(Some(105))));
    assert_eq!(header(&mut stage), "5h, paid with credits, $1.05, Week 6%");
    tell(&mut stage, |limits| limits.reached = None);
    let state = label(&mut stage, "limits-state");
    assert_eq!(state, "Claude is back on your plan. Your credits stay at $1.05 this month.", "it stays until Escape");
    stage.press("escape");
    stage.wait(ANSWER);
    stage.click("limits");
    stage.wait(ANSWER);
    assert!(is_there(&mut stage, "limits-view") && !is_there(&mut stage, "limits-state"));
}

#[test]
fn a_rest_of_the_page_lasts_as_long_as_the_limit() {
    let mut stage = open("limits-waits");
    stage.wait(Duration::from_secs(180));
    assert_eq!(header(&mut stage), "5h Back at 16:20, Week 6%");
    command(&mut stage, Command::Stop { thread: "th_limit".into() });
    let text = "5-hour limit reached. Your plan starts again at 16:20.";
    assert_eq!(label(&mut stage, "limits-state"), text, "no thread waits any more");
}

#[test]
fn limits_that_are_not_known_leave_the_header_and_open_from_the_commands() {
    let mut stage = open("thread");
    tell(&mut stage, |limits| *limits = Limits::default());
    assert!(!is_there(&mut stage, "limits"));
    dispatch(&mut stage, Open(Overlay::Limits));
    assert!(is_there(&mut stage, "limits-view") && !is_there(&mut stage, "limits-state"));
}

#[test]
fn the_wait_ends_one_time_when_the_user_stops_it_two_times() {
    let mut stage = open("chat-limited");
    let stop = Command::Stop { thread: "th_limit".into() };
    command(&mut stage, stop.clone());
    command(&mut stage, stop);
    stage.wait(EFFECT);
    let goes_on = replica(&mut stage, |replica| replica.threads[&"th_limit".into()].goes_on());
    assert_eq!(goes_on, None);
    assert!(!label(&mut stage, "thread-th_limit").contains("Back at"));
}

#[test]
fn a_wait_that_the_user_stopped_leaves_a_button_for_the_end_of_the_limit() {
    let mut stage = open("chat-limited");
    stage.click(("stop-waiting", 0usize));
    stage.wait(EFFECT);
    tell(&mut stage, |limits| limits.reached = None);
    stage.click(("go-on", 0usize));
    stage.wait(EFFECT);
    let turns = replica(&mut stage, |replica| replica.open[&"th_limit".into()].turns.len());
    assert_eq!(turns, 2);
}

#[test]
fn a_thread_that_the_app_starts_again_says_why_and_when() {
    let mut stage = open("chat-tries");
    assert_eq!(label(&mut stage, ("ended", 1usize)), "API Error: Unable to connect to API. Claude goes on at 14:19.");
    assert!(is_there(&mut stage, ("go-on", 1usize)) && is_there(&mut stage, ("stop-waiting", 1usize)));
    assert!(label(&mut stage, "thread-th_limit").contains("Back at 14:19"), "the list shows no failure");
}

#[test]
fn the_panel_gives_the_time_of_a_thread_that_does_not_go_on_with_the_limit() {
    let mut stage = open("limits-waits");
    tell(&mut stage, |limits| {
        let now = Timestamp(limits.at.0);
        limits.reached = limits.reached.map(|reached| Reached { ends_at: Some(now), ..reached });
    });
    assert_eq!(label(&mut stage, "limits-state"), "The limit is reset. Claude goes on at 16:20.");
}
