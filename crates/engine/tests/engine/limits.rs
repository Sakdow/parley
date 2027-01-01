//! The plan has nothing left: the work waits for the end of the limit, or the credits of the account pay.

use crate::app::{App, Window};
use fake_claude::{Scenario, Turn as Plays};
use protocol::*;
use serde_json::json;

fn thread(window: &mut Window) -> ThreadId {
    let workspace = window.workspace("Work", &[]);
    window.thread(&workspace, Vec::new())
}

fn plan(window: &Window) -> Option<LimitState> {
    Some(window.replica.limits.as_ref()?.plan(Timestamp::now()))
}

/// Claude stops on a limit of `secs`, and the thread says when it goes on.
fn stops(window: &mut Window, thread: &ThreadId) {
    let first = window.send(thread, "Sum up the notes");
    assert!(window.end(thread, &first).state.is_limited());
    let at = window.until("the time of the end", |window| window.replica.threads[thread].goes_on());
    assert!(at > Timestamp::now());
    assert!(matches!(plan(window), Some(LimitState::Waits(Reached { limit: PlanLimit::FiveHours, .. }))));
}

fn goes_on(window: &mut Window, thread: &ThreadId) {
    let next = window.until("the next turn", |window| {
        let turns = &window.replica.open.get(thread)?.turns;
        turns.values().find(|turn| turn.text == "Continue." && !turn.state.is_open()).cloned()
    });
    assert_eq!(next.state, TurnState::Done);
    assert_eq!(window.story(thread, &next.id), ["say Here is the end."]);
    assert_eq!(window.replica.threads[thread].goes_on_at, None);
}

fn story(secs: i64) -> Scenario {
    Scenario::new()
        .turn(Plays::new().say("I read the notes.").limited(secs))
        .turn(Plays::on("Continue.").say("Here is the end."))
}

#[test]
fn what_a_limit_stopped_goes_on_alone_at_its_end() {
    let app = App::new(story(2));
    let mut window = app.window();
    let thread = thread(&mut window);
    stops(&mut window, &thread);
    goes_on(&mut window, &thread);
    window.until("the end of the limit", |window| (plan(window) == Some(LimitState::Open)).then_some(()));
}

#[test]
fn an_engine_that_starts_again_keeps_the_time_of_the_limit() {
    let mut app = App::new(story(4));
    let mut window = app.window();
    let thread = thread(&mut window);
    stops(&mut window, &thread);
    app.kill();
    app.start();
    let mut window = app.window();
    window.show(&thread);
    goes_on(&mut window, &thread);
}

#[test]
fn the_credits_pay_when_the_plan_has_nothing_left_and_the_app_says_the_amount() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::new().limits(80., 10.).credits(1_240, 10_000).say("I go on."))
            .turn(Plays::new().credits(1_310, 10_000).say("Again.")),
    );
    let mut window = app.window();
    let thread = thread(&mut window);
    for amount in [1_240, 1_310] {
        let turn = window.send(&thread, "Go");
        assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
        window.until("the amount", |window| {
            let limits = window.replica.limits.as_ref()?;
            (limits.credits.as_ref()?.used == Some(amount)).then_some(())
        });
        assert!(matches!(plan(&window), Some(LimitState::Paid(_))));
    }
}

/// Until the app gives a time to the thread again, or starts it one time more.
fn tries_again(window: &mut Window, thread: &ThreadId) {
    window.until("the end of the first start", |window| {
        let turns = &window.replica.open.get(thread)?.turns;
        turns.values().find(|turn| turn.text == "Continue." && !turn.state.is_open()).cloned()
    });
    let at = window.until("the next start", |window| window.replica.threads[thread].goes_on());
    assert!(at > Timestamp::now());
}

#[test]
fn a_thread_waits_for_the_network_after_the_end_of_the_limit() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::new().say("I read the notes.").limited(1))
            .turn(Plays::on("Continue.").fail("API Error: Unable to connect to API")),
    );
    let mut window = app.window();
    let thread = thread(&mut window);
    stops(&mut window, &thread);
    tries_again(&mut window, &thread);
}

#[test]
fn a_thread_waits_again_when_the_plan_starts_after_its_time() {
    let app = App::new(
        Scenario::new().turn(Plays::new().say("I read the notes.").limited(1)).turn(Plays::on("Continue.").limited(-2)),
    );
    let mut window = app.window();
    let thread = thread(&mut window);
    stops(&mut window, &thread);
    tries_again(&mut window, &thread);
}

/// Claude Code refuses without the time of the end, then the usage says it.
#[test]
fn the_usage_gives_the_end_that_the_refusal_does_not_say() {
    let refused = json!({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected",
                         "rateLimitType": "five_hour", "utilization": 1.0}});
    let said = json!({"type": "assistant", "error": "rate_limit", "message": {"role": "assistant",
                      "model": "<synthetic>", "content": [{"type": "text", "text": "You've hit your session limit"}]}});
    let app = App::new(
        Scenario::new()
            .turn(Plays::new().limits(100., 10.).raw(refused).raw(said).fail("You've hit your session limit")),
    );
    let mut window = app.window();
    let thread = thread(&mut window);
    stops(&mut window, &thread);
}

#[test]
fn a_wait_comes_back_with_the_undo_of_an_archive() {
    let app = App::new(story(60));
    let mut window = app.window();
    let thread = thread(&mut window);
    stops(&mut window, &thread);
    let at = window.replica.threads[&thread].goes_on();
    window.command(Command::Archive { thread: thread.clone() }).unwrap();
    window.command(Command::Unarchive { thread: thread.clone() }).unwrap();
    let back = window.until("the wait", |window| window.replica.threads[&thread].goes_on());
    assert_eq!(Some(back), at);
}

#[test]
fn what_waits_goes_on_when_the_plan_has_room_before_its_time() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::on("Sum up").say("I read the notes.").limited(3_600))
            .turn(Plays::on("Hello").limits(3., 10.).say("Hello."))
            .turn(Plays::on("Continue.").say("Here is the end.")),
    );
    let mut window = app.window();
    let thread = thread(&mut window);
    stops(&mut window, &thread);
    let workspace = window.replica.threads[&thread].workspace.clone();
    let other = window.thread(&workspace, Vec::new());
    window.send(&other, "Hello");
    window.show(&thread);
    goes_on(&mut window, &thread);
}
