//! The conversation goes back to a message: in its thread, with or without the files, or in a new thread.

use crate::app::App;
use fake_claude::{Scenario, Turn as Plays};
use protocol::*;
use std::fs;

const FILE: (&str, &str) = ("src/a.ts", "export const a = 1;\n");

fn pair<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2).find(|pair| pair[0] == flag).map(|pair| pair[1].as_str())
}

#[test]
fn going_back_forgets_the_turns_after_and_resumes_claude_at_the_last_kept_answer() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let one = window.send(&thread, "one");
    let reply = window.end(&thread, &one).reply.expect("the end of a turn names the last answer");
    let two = window.send(&thread, "two");
    window.end(&thread, &two);
    window.status(&thread, ThreadStatus::Idle);

    let rewind = Command::Rewind { thread: thread.clone(), turn: one.clone(), files: false, text: None };
    window.command(rewind).unwrap();
    window.until("the second turn goes", |window| window.turn(&thread, &two).is_none().then_some(()));
    assert!(window.turn(&thread, &one).is_some(), "the turn of the point stays");
    let three = window.send(&thread, "three");
    window.end(&thread, &three);

    let starts = app.claude.starts();
    assert_eq!(starts.len(), 2, "the change of point starts Claude Code again");
    let last = starts.last().unwrap();
    assert_eq!(pair(last, "--resume-session-at"), Some(reply.as_str()), "{last:?}");
    assert!(!last.contains(&"--fork-session".to_string()));
    let next = window.send(&thread, "four");
    window.end(&thread, &next);
    assert_eq!(app.claude.starts().len(), 2, "the point is used once");
}

#[test]
fn a_changed_first_message_brings_the_files_back_and_starts_a_new_conversation() {
    let app = App::new(Scenario::new().turn(Plays::on("Put 2").edit_file("src/a.ts", "a = 1", "a = 2").say("Done.")));
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo }]);
    let one = window.send(&thread, "Put 2 in a");
    window.end(&thread, &one);
    window.status(&thread, ThreadStatus::Idle);
    assert_eq!(fs::read_to_string(folder.join("src/a.ts")).unwrap(), "export const a = 2;\n");

    let text = Some("Put 3 in a".to_string());
    window.command(Command::Rewind { thread: thread.clone(), turn: one.clone(), files: true, text }).unwrap();
    let again = window.until("the new message", |window| {
        let turns = &window.replica.open.get(&thread)?.turns;
        turns.values().find(|turn| turn.text == "Put 3 in a" && !turn.state.is_open()).map(|turn| turn.id.clone())
    });
    assert!(window.turn(&thread, &one).is_none(), "the old message goes");
    assert_eq!(fs::read_to_string(folder.join("src/a.ts")).unwrap(), FILE.1, "the files are as before the message");
    assert_eq!(window.story(&thread, &again), ["say Put 3 in a"]);
    let last = app.claude.starts().pop().unwrap();
    assert!(!last.contains(&"--resume".to_string()), "nothing of Claude comes before the first message: {last:?}");
}

#[test]
fn a_new_thread_from_a_message_continues_its_conversation_apart() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let one = window.send(&thread, "one");
    let first = window.end(&thread, &one);
    let two = window.send(&thread, "two");
    window.end(&thread, &two);
    window.status(&thread, ThreadStatus::Idle);
    let session = window.replica.threads[&thread].session.clone().unwrap();

    let branch = ThreadId::new();
    window.command(Command::Branch { id: branch.clone(), thread: thread.clone(), turn: one }).unwrap();
    let from = window.until("the new thread", |window| window.replica.threads.get(&branch)?.branched_from.clone());
    assert_eq!(from, Branched { thread: thread.clone(), turn: first.index });
    window.show(&branch);
    let three = window.send(&branch, "three");
    window.end(&branch, &three);

    let last = app.claude.starts().pop().unwrap();
    assert_eq!(pair(&last, "--resume"), Some(session.as_str()), "{last:?}");
    assert_eq!(pair(&last, "--resume-session-at"), first.reply.as_deref());
    assert!(last.contains(&"--fork-session".to_string()));
    let own = window.until("the session of the new thread", |window| window.replica.threads[&branch].session.clone());
    assert_ne!(own, session, "the old thread keeps its conversation");
    assert!(window.turn(&thread, &two).is_some());
}
