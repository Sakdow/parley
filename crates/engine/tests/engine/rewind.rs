//! The conversation goes back to a message: in its thread, with or without the files, or in a new thread.

use crate::app::{App, Window, until};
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
fn a_command_without_an_answer_of_claude_does_not_block_the_way_back() {
    let itself = serde_json::json!({ "type": "system", "subtype": "local_command_output", "content": "Used 1%" });
    let app = App::new(Scenario::new().turn(Plays::on("/context").raw(itself)).turn(Plays::on("/clear")));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let say = |window: &mut crate::app::Window, text: &str| {
        let turn = window.send(&thread, text);
        window.end(&thread, &turn)
    };
    let reply = say(&mut window, "one").reply;
    let context = say(&mut window, "/context");
    assert_eq!((context.state, context.reply), (TurnState::Done, None));
    window.status(&thread, ThreadStatus::Idle);
    let back = |turn: TurnId| Command::Rewind { thread: thread.clone(), turn, files: false, text: None };
    window.command(back(context.id)).unwrap();
    assert_eq!(say(&mut window, "two").state, TurnState::Done, "a message sent at once does not go with the turns");
    assert_eq!(pair(&app.claude.starts().pop().unwrap(), "--resume-session-at"), reply.as_deref());

    let clear = say(&mut window, "/clear");
    say(&mut window, "three");
    window.status(&thread, ThreadStatus::Idle);
    window.command(back(clear.id)).unwrap();
    say(&mut window, "four");
    let last = app.claude.starts().pop().unwrap();
    assert!(!last.contains(&"--resume".to_string()), "the conversation starts after the clear: {last:?}");
}

/// Claude works on "Go", and reads the messages of `texts` between two steps.
fn joined(texts: &[&str]) -> (App, Window, ThreadId, Vec<TurnId>) {
    let app = App::new(
        Scenario::new()
            .turn(Plays::on("Go").say("I look.").run("sleep 1").run("echo two").say("First."))
            .turn(Plays::on("the other file").say("Yes, this one.")),
    );
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let mut turns = vec![window.send(&thread, "Go")];
    window.until("the command", |window| (window.story(&thread, &turns[0]).len() > 1).then_some(()));
    turns.extend(texts.iter().map(|text| window.send(&thread, text)));
    for turn in &turns {
        assert_eq!(window.end(&thread, turn).state, TurnState::Done);
    }
    window.status(&thread, ThreadStatus::Idle);
    (app, window, thread, turns)
}

#[test]
fn a_message_that_joined_the_work_changes_and_leaves_again() {
    let (app, mut window, thread, turns) = joined(&["No, the other file"]);
    let reply = window.turn(&thread, &turns[0]).unwrap().reply.clone().expect("the first turn has its last answer");
    let text = Some("Yes, the first file".to_string());
    window.command(Command::Rewind { thread: thread.clone(), turn: turns[1].clone(), files: false, text }).unwrap();
    window.until("the new message", |window| {
        let turns = &window.replica.open.get(&thread)?.turns;
        turns.values().find(|turn| turn.text == "Yes, the first file" && turn.state == TurnState::Done).map(drop)
    });
    assert!(window.turn(&thread, &turns[1]).is_none() && window.turn(&thread, &turns[0]).is_some());
    let last = app.claude.starts().pop().unwrap();
    assert_eq!(pair(&last, "--resume-session-at"), Some(reply.as_str()), "{last:?}");
}

#[test]
fn two_messages_that_claude_read_together_do_not_part() {
    let (app, mut window, thread, turns) = joined(&["Not this one", "Take the other file"]);
    assert_eq!(window.turn(&thread, &turns[1]).unwrap().reply, None);
    let text = Some("Take the first file".to_string());
    window.command(Command::Rewind { thread: thread.clone(), turn: turns[2].clone(), files: false, text }).unwrap();
    let refusal = window.until("the refusal", |window| {
        window.live.iter().find_map(|live| match live {
            Live::Trouble { refusal, .. } => Some(refusal.to_string()),
            _ => None,
        })
    });
    assert!(refusal.contains("two messages together"), "{refusal}");
    assert!(window.turn(&thread, &turns[2]).is_some(), "the message stays");
    assert_eq!(app.claude.starts().len(), 1);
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
    assert_eq!((&from.thread, from.turn, from.answered), (&thread, first.index, Some(first.index)));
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

/// Two messages that change files, then the work of the user in the same folder.
fn changed_twice(app: &App) -> (Window, ThreadId, TurnId, std::path::PathBuf) {
    let folder = app.repo("nodes", &[FILE, ("src/total.ts", "export const total = 1;\n")]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo }]);
    let one = window.send(&thread, "Put 2 in a");
    window.end(&thread, &one);
    let two = window.send(&thread, "Add a file");
    window.end(&thread, &two);
    window.until("the files of the message", |window| (!window.turn(&thread, &two)?.changed.is_empty()).then_some(()));
    fs::write(folder.join("src/total.ts"), "export const total = 7;\n").unwrap();
    fs::write(folder.join("NOTES.txt"), "mine\n").unwrap();
    (window, thread, two, folder)
}

fn two_changes() -> Scenario {
    Scenario::new()
        .turn(Plays::on("Put 2").edit_file("src/a.ts", "a = 1", "a = 2").say("Done."))
        .turn(Plays::on("Add a file").write_file("src/new.ts", "export const n = 1;\n").say("Added."))
}

fn mine_stays(folder: &std::path::Path) {
    let read = |path: &str| fs::read_to_string(folder.join(path)).unwrap_or_default();
    assert!(!folder.join("src/new.ts").exists(), "the file of the message goes");
    assert_eq!(read("src/a.ts"), "export const a = 2;\n", "the change of the message before stays");
    assert_eq!(read("src/total.ts"), "export const total = 7;\n", "the change of the user stays");
    assert_eq!(read("NOTES.txt"), "mine\n", "the file of the user stays");
}

#[test]
fn going_back_with_the_files_leaves_what_the_messages_did_not_change() {
    let app = App::new(two_changes());
    let (mut window, thread, two, folder) = changed_twice(&app);
    let text = Some("Add nothing".to_string());
    window.command(Command::Rewind { thread: thread.clone(), turn: two, files: true, text }).unwrap();
    window.until("the new message", |window| {
        let turns = &window.replica.open.get(&thread)?.turns;
        turns.values().find(|turn| turn.text == "Add nothing" && !turn.state.is_open()).map(drop)
    });
    mine_stays(&folder);
}

#[test]
fn a_restore_of_the_files_leaves_what_the_messages_did_not_change() {
    let app = App::new(two_changes());
    let (mut window, thread, two, folder) = changed_twice(&app);
    let checkpoint = window.turn(&thread, &two).and_then(|turn| turn.checkpoint.clone()).unwrap();
    let Reply::RestorePlan(plan) = window.ask(Query::RestorePlan { checkpoint: checkpoint.clone() }).unwrap() else {
        panic!("a plan")
    };
    let paths: Vec<&str> = plan.iter().flat_map(|repo| &repo.files).map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["src/new.ts"]);
    window.command(Command::Restore { checkpoint }).unwrap();
    window.until("the note of the files", |window| {
        let mut turns = window.replica.open.get(&thread)?.turns.values();
        turns.any(|turn| matches!(turn.origin, Origin::Restored { files: 1, .. })).then_some(())
    });
    mine_stays(&folder);
}

#[test]
fn claude_learns_the_files_that_stay_changed_when_only_the_messages_go() {
    let app = App::new(two_changes());
    let (mut window, thread, two, folder) = changed_twice(&app);
    let text = Some("Add nothing".to_string());
    window.command(Command::Rewind { thread: thread.clone(), turn: two, files: false, text }).unwrap();
    window.until("the new message", |window| {
        let turns = &window.replica.open.get(&thread)?.turns;
        turns.values().find(|turn| turn.text == "Add nothing" && !turn.state.is_open()).map(drop)
    });
    assert!(folder.join("src/new.ts").exists());
    let asked = app.asked().pop().unwrap();
    assert!(asked.contains("stay in the files: `src/new.ts`.") && asked.ends_with("\n\nAdd nothing"), "{asked}");
    let next = window.send(&thread, "And now");
    window.end(&thread, &next);
    assert_eq!(app.asked().pop().unwrap(), "And now", "one message tells it");
}

#[test]
fn claude_learns_again_the_files_that_stay_when_the_message_that_told_it_goes() {
    for files in [false, true] {
        let app = App::new(two_changes());
        let (mut window, thread, two, folder) = changed_twice(&app);
        let mut last = two;
        for (text, files) in [("Add nothing", false), ("Say why", files)] {
            let again = Command::Rewind { thread: thread.clone(), turn: last, files, text: Some(text.into()) };
            window.command(again).unwrap();
            last = window.until(text, |window| {
                let turns = &window.replica.open.get(&thread)?.turns;
                turns.values().find(|turn| turn.text == text && !turn.state.is_open()).map(|turn| turn.id.clone())
            });
            let asked = app.asked().pop().unwrap();
            assert!(asked.contains("stay in the files: `src/new.ts`.") && asked.ends_with(text), "{files}: {asked}");
        }
        assert!(folder.join("src/new.ts").exists());
    }
}

#[test]
fn one_message_only_tells_the_files_that_stay_changed() {
    let app = App::new(two_changes().turn(Plays::on("Add nothing").wait(1500).say("Nothing.")));
    let (mut window, thread, two, _) = changed_twice(&app);
    let text = Some("Add nothing".to_string());
    window.command(Command::Rewind { thread: thread.clone(), turn: two, files: false, text }).unwrap();
    window.until("the new message", |_| app.asked().iter().any(|text| text.ends_with("Add nothing")).then_some(()));
    let next = window.send(&thread, "And now");
    window.end(&thread, &next);
    let told: Vec<String> = app.asked().into_iter().filter(|text| text.contains("stay in the files")).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].ends_with("Add nothing"), "{told:?}");
}

#[test]
fn the_files_of_a_message_that_goes_stay_the_work_of_claude() {
    let app = App::new(two_changes());
    let (mut window, thread, two, _) = changed_twice(&app);
    window.command(Command::Rewind { thread: thread.clone(), turn: two.clone(), files: false, text: None }).unwrap();
    let one = window.replica.open[&thread].turns.values().next().unwrap().clone();
    window.command(Command::Rewind { thread: thread.clone(), turn: one.id, files: false, text: None }).unwrap();
    window.until("the second message goes", |window| window.turn(&thread, &two).is_none().then_some(()));
    let Reply::Plan(plan) = window.ask(Query::Plan { thread }).unwrap() else { panic!("a plan") };
    assert_eq!(plan.repos[0].files, ["src/a.ts", "src/new.ts"], "the files of the user do not leave");
    let checkpoint = one.checkpoint.unwrap();
    let Reply::RestorePlan(plan) = window.ask(Query::RestorePlan { checkpoint }).unwrap() else { panic!("a plan") };
    let paths: Vec<&str> = plan.iter().flat_map(|repo| &repo.files).map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["src/a.ts", "src/new.ts"]);
}

#[test]
fn a_file_that_is_back_as_it_was_does_not_stay_changed() {
    let app = App::new(two_changes());
    let (mut window, thread, two, folder) = changed_twice(&app);
    fs::remove_file(folder.join("src/new.ts")).unwrap();
    let text = Some("Add nothing".to_string());
    window.command(Command::Rewind { thread: thread.clone(), turn: two, files: false, text }).unwrap();
    until("the new message", || app.asked().iter().any(|text| text.ends_with("Add nothing")).then_some(()));
    let asked = app.asked().pop().unwrap();
    assert!(!asked.contains("src/new.ts"), "{asked}");
}

#[test]
fn claude_learns_the_files_of_a_turn_that_the_app_cut_when_its_message_goes() {
    let cut = Plays::on("Add a file").write_file("src/new.ts", "export const n = 1;\n").say("Added.").hang();
    let mut app = App::new(Scenario::new().turn(cut));
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo }]);
    let turn = window.send(&thread, "Add a file");
    window.until("the file", |window| (window.story(&thread, &turn).len() == 2).then_some(()));
    app.kill();
    app.start();
    let mut window = app.window();
    window.show(&thread);
    let text = Some("Go on".to_string());
    window.command(Command::Rewind { thread, turn, files: false, text }).unwrap();
    until("the new message", || app.asked().iter().any(|text| text.ends_with("Go on")).then_some(()));
    let asked = app.asked().pop().unwrap();
    assert!(asked.contains("stay in the files: `src/new.ts`."), "{asked}");
}

#[test]
fn a_restore_knows_the_files_of_a_turn_that_the_app_cut() {
    let cut = Plays::on("Add a file").write_file("src/new.ts", "export const n = 1;\n").say("Added.").hang();
    let mut app = App::new(Scenario::new().turn(cut));
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo }]);
    let turn = window.send(&thread, "Add a file");
    window.until("the file", |window| (window.story(&thread, &turn).len() == 2).then_some(()));
    app.kill();
    fs::write(folder.join("NOTES.txt"), "mine\n").unwrap();
    app.start();
    let mut window = app.window();
    window.show(&thread);
    let checkpoint = window.turn(&thread, &turn).and_then(|turn| turn.checkpoint.clone()).unwrap();
    let Reply::RestorePlan(plan) = window.ask(Query::RestorePlan { checkpoint }).unwrap() else { panic!("a plan") };
    let paths: Vec<&str> = plan.iter().flat_map(|repo| &repo.files).map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["src/new.ts"], "the note of the user is not a file of Claude");
}
