//! The login of Claude Code ends, and the user signs in from the app.

use crate::app::{App, Window};
use fake_claude::{Scenario, SignIn, Turn as Plays};
use protocol::*;

fn login(window: &mut Window, what: &str, is_it: impl Fn(&Login) -> bool) {
    window.until(what, |window| is_it(&window.replica.claude.login).then_some(()));
}

fn thread(window: &mut Window) -> ThreadId {
    let workspace = window.workspace("Work", &[]);
    window.thread(&workspace, Vec::new())
}

#[test]
fn a_sign_in_starts_the_work_again_and_the_command_never_shows() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::new().say("I read the notes.").signed_out())
            .turn(Plays::on("Continue.").say("Here is the end.")),
    );
    let mut window = app.window();
    let thread = thread(&mut window);
    assert_eq!(window.replica.claude.login, Login::Fine);
    let first = window.send(&thread, "Sum up the notes");
    let ended = window.end(&thread, &first);
    assert!(ended.state.is_signed_out(), "{:?}", ended.state);
    assert_eq!(window.story(&thread, &first), ["say I read the notes."], "no text sends the user to a terminal");
    login(&mut window, "the end of the login", |login| *login == Login::Out);

    window.command(Command::SignIn).unwrap();
    login(&mut window, "the new login", |login| *login == Login::Fine);
    let next = window.until("the next turn", |window| {
        let turns = &window.replica.open.get(&thread)?.turns;
        turns.values().find(|turn| turn.text == "Continue." && !turn.state.is_open()).cloned()
    });
    assert_eq!(next.state, TurnState::Done);
    assert_eq!(window.story(&thread, &next.id), ["say Here is the end."]);
}

#[test]
fn a_sign_in_that_fails_says_why_and_a_cancel_brings_the_button_back() {
    let refused = SignIn::Fails { text: "Login failed: the account has no plan".into() };
    for (plays, waits) in [(refused, false), (SignIn::Waits, true)] {
        let app = App::new(Scenario::new().sign_in(plays).turn(Plays::new().signed_out()));
        let mut window = app.window();
        let thread = thread(&mut window);
        let turn = window.send(&thread, "Go");
        window.end(&thread, &turn);
        login(&mut window, "the end of the login", |login| *login == Login::Out);
        window.command(Command::SignIn).unwrap();
        if waits {
            login(&mut window, "the browser", |login| *login == Login::Waiting);
            window.command(Command::SignIn).unwrap();
            window.command(Command::CancelSignIn).unwrap();
            login(&mut window, "the cancel", |login| *login == Login::Out);
        } else {
            let reason = "Login failed: the account has no plan";
            login(&mut window, "the reason", |login| *login == Login::Failed { reason: reason.into() });
        }
        assert!(window.replica.threads[&thread].status.is_signed_out(), "nothing starts without a login");
    }
}

#[test]
fn a_login_from_a_terminal_counts_when_claude_answers() {
    let app = App::new(Scenario::new().turn(Plays::new().signed_out()).turn(Plays::on("Again").say("Yes.")));
    let mut window = app.window();
    let thread = thread(&mut window);
    let turn = window.send(&thread, "Go");
    window.end(&thread, &turn);
    login(&mut window, "the end of the login", |login| *login == Login::Out);
    let next = window.send(&thread, "Again");
    assert_eq!(window.end(&thread, &next).state, TurnState::Done);
    login(&mut window, "the login that works", |login| *login == Login::Fine);
}
