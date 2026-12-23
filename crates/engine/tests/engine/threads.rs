//! A conversation from the first message to the files on the disk.

use crate::app::App;
use fake_claude::{Scenario, Turn as Plays, run, write_file};
use protocol::*;
use serde_json::json;
use std::{fs, time::Duration, time::Instant};

const FILE: (&str, &str) = ("src/a.ts", "export const a = 1;\n");

#[test]
fn a_message_changes_a_file_and_the_files_come_back() {
    let plays = Plays::new()
        .think("The value is wrong")
        .edit_file("src/a.ts", "a = 1", "a = 2")
        .run("cat src/a.ts")
        .stream("The value is 2 now.", 4, 20);
    let app = App::new(Scenario::new().turn(plays));
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);

    let turn = window.send(&thread, "Put 2 in a");
    let ended = window.end(&thread, &turn);
    assert_eq!(ended.state, TurnState::Done, "{:?}", window.story(&thread, &turn));
    assert_eq!(
        window.story(&thread, &turn),
        ["think The value is wrong", "Edit src/a.ts Done", "Run cat src/a.ts Done", "say The value is 2 now."]
    );
    assert!(window.live.iter().any(|live| matches!(live, Live::Text { .. })), "the text comes during the turn");
    assert_eq!(fs::read_to_string(folder.join("src/a.ts")).unwrap(), "export const a = 2;\n");
    window.status(&thread, ThreadStatus::Idle);

    let changed = window.until("the files of the turn", |window| {
        let turn = window.turn(&thread, &turn)?;
        (!turn.changed.is_empty()).then(|| turn.changed.clone())
    });
    assert_eq!((changed[0].path.as_str(), changed[0].added, changed[0].removed), ("src/a.ts", 1, 1));
    let Reply::Changes(changes) = window.ask(Query::Changes { thread: thread.clone() }).unwrap() else { panic!() };
    assert_eq!((changes[0].repo.clone(), changes[0].files.len()), (repo, 1));

    let checkpoint = window.turn(&thread, &turn).unwrap().checkpoint.clone().unwrap();
    let Reply::RestorePlan(plan) = window.ask(Query::RestorePlan { checkpoint: checkpoint.clone() }).unwrap() else {
        panic!()
    };
    assert_eq!(plan.len(), 1);
    window.command(Command::Restore { checkpoint }).unwrap();
    crate::app::until("the old text", || {
        (fs::read_to_string(folder.join("src/a.ts")).unwrap() == FILE.1).then_some(())
    });
}

#[test]
fn the_thread_shows_what_is_not_committed_and_all_that_it_changed() {
    let app = App::new(Scenario::new().turn(Plays::new().edit_file("src/a.ts", "a = 1", "a = 2")));
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo }]);
    let turn = window.send(&thread, "Put 2 in a");
    window.end(&thread, &turn);
    window.status(&thread, ThreadStatus::Idle);
    window.until("the files of the turn", |window| (!window.turn(&thread, &turn)?.changed.is_empty()).then_some(()));
    app.git(&folder, &["commit", "-q", "-a", "-m", "feat: put 2 in a"]);
    fs::write(folder.join("src/b.ts"), "export const b = 1;\n").unwrap();

    let mut files = |query| {
        let Reply::Changes(changes) = window.ask(query).unwrap() else { panic!() };
        let mut files: Vec<(String, bool)> = changes
            .iter()
            .flat_map(|repo| repo.files.iter().map(|file| (file.path.clone(), repo.by_claude.contains(&file.path))))
            .collect();
        files.sort();
        files
    };
    let b = ("src/b.ts".to_string(), false);
    assert_eq!(files(Query::Changes { thread: thread.clone() }), std::slice::from_ref(&b));
    assert_eq!(files(Query::AllChanges { thread }), [("src/a.ts".to_string(), true), b]);
}

#[test]
fn one_block_of_a_turn_goes_out_and_comes_back_and_claude_hears_of_it() {
    let lines: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    let plays = Plays::new().edit_file("src/a.ts", "line 2\n", "line 2\nfirst\n").edit_file(
        "src/a.ts",
        "line 25\n",
        "second\n",
    );
    let app = App::new(Scenario::new().turn(plays).turn(Plays::new().say("Read again.")));
    let folder = app.repo("nodes", &[("src/a.ts", &lines)]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&thread, "Change a");
    window.end(&thread, &turn);
    window.status(&thread, ThreadStatus::Idle);
    let checkpoint = window.turn(&thread, &turn).unwrap().checkpoint.clone().unwrap();

    let since = Query::ChangesSince { checkpoint: checkpoint.clone() };
    let Reply::Changes(changes) = window.ask(since).unwrap() else { panic!() };
    let starts: Vec<u32> = changes[0].files[0].hunks.iter().map(|hunk| hunk.new_start).collect();
    assert_eq!((changes[0].repo.clone(), starts), (repo.clone(), vec![1, 23]));
    let block = RevertedBlock { repo, path: "src/a.ts".into(), line: 23, context: String::new(), back: false };
    let revert = |back| Command::RevertBlock {
        checkpoint: checkpoint.clone(),
        block: RevertedBlock { back, ..block.clone() },
        old_path: None,
    };
    // `git apply` removes the file before it writes the new text, so a read can find no file.
    let read = || fs::read_to_string(folder.join("src/a.ts")).ok();
    window.command(revert(false)).unwrap();
    crate::app::until("the second block out", || {
        (read()? == lines.replace("line 2\n", "line 2\nfirst\n")).then_some(())
    });
    window.command(revert(true)).unwrap();
    crate::app::until("the second block back", || read()?.contains("second\n").then_some(()));
    window.command(revert(false)).unwrap();
    crate::app::until("the second block out again", || (!read()?.contains("second\n")).then_some(()));
    // The file changes before the engine records the change, and Claude hears only of what it recorded.
    window.until("the three changes of the block", |window| {
        let open = window.replica.open.get(&thread)?;
        let restored = open.turns.values().filter(|turn| matches!(turn.origin, Origin::Restored { .. })).count();
        (restored == 3).then_some(())
    });

    let next = window.send(&thread, "Go on");
    window.end(&thread, &next);
    let mut users = app.claude.received().into_iter().filter(|message| message["type"] == "user");
    let message = users.next_back().unwrap().to_string();
    assert!(message.contains("`src/a.ts:23`"), "{message}");
}

#[test]
fn the_second_message_continues_the_same_session() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    for text in ["one", "two"] {
        let turn = window.send(&thread, text);
        assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
        assert_eq!(window.story(&thread, &turn), [format!("say {text}")]);
    }
    assert_eq!(app.claude.starts().len(), 1, "one process for the two messages");
    let equipment = Query::Equipment { thread: thread.clone() };
    let Reply::Equipment(first) = window.ask(equipment.clone()).unwrap() else { panic!() };
    assert_eq!(first.server_weights, [], "the list does not wait for the count of Claude Code");
    window.until("the count of the context", |window| {
        window.live.iter().any(|live| matches!(live, Live::Weights { thread: of, .. } if *of == thread)).then_some(())
    });
    let Reply::Equipment(known) = window.ask(equipment).unwrap() else { panic!() };
    assert_eq!(known.server_weights[0].label, "app");
    assert_eq!(known.server_weights[0].tokens, app.claude.tools().len() as u32 * 100);
}

#[test]
fn remote_control_starts_claude_code_and_a_message_from_the_claude_app_is_a_turn() {
    let app = App::new(Scenario::new().phone("From the phone"));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    window.command(Command::SetRemote { thread: thread.clone(), on: true }).unwrap();
    let url = window.until("the link of Remote Control", |window| match &window.replica.threads.get(&thread)?.remote {
        Remote::On { url } => Some(url.clone()),
        _ => None,
    });
    assert!(url.starts_with("https://claude.ai/code/"), "{url}");
    let from_phone = |window: &crate::app::Window| -> Vec<Turn> {
        let open = window.replica.open.get(&thread);
        open.into_iter().flat_map(|open| open.turns.values()).filter(|t| t.origin == Origin::Remote).cloned().collect()
    };
    let phone = window.until("the message of the Claude app", |window| {
        from_phone(window).into_iter().find(|turn| !turn.state.is_open())
    });
    assert_eq!((phone.text.as_str(), &phone.state), ("From the phone", &TurnState::Done));
    assert_eq!(window.story(&thread, &phone.id), ["say From the phone"]);

    let mine = window.send(&thread, "From the window");
    assert_eq!(window.end(&thread, &mine).origin, Origin::You);
    assert_eq!(from_phone(&window).len(), 1, "Claude Code replays the message of the window, which stays one turn");
    assert_eq!(app.claude.starts().len(), 1);

    window.command(Command::SetRemote { thread: thread.clone(), on: false }).unwrap();
    window.until("the end of the link", |window| window.replica.threads.get(&thread)?.remote.is_off().then_some(()));
    let asked = |on: bool| {
        app.claude
            .received()
            .iter()
            .any(|line| line["request"]["subtype"] == "remote_control" && line["request"]["enabled"] == on)
    };
    crate::app::until("the request that ends the link", || asked(false).then_some(()));
    assert!(asked(true));
}

#[test]
fn a_subagent_keeps_its_text_under_its_call() {
    let plays = Plays::new().agent("Read the logs", |agent| agent.say("The logs are empty.").run("ls")).say("Done.");
    let app = App::new(Scenario::new().turn(plays));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Look");
    window.end(&thread, &turn);
    let steps: Vec<Step> = window.replica.open[&thread].steps_of(&turn).cloned().collect();
    let call = steps.iter().find_map(|step| match &step.body {
        StepBody::Tool(tool) if tool.verb == ToolVerb::Agent => Some(tool.call.clone()),
        _ => None,
    });
    let call = call.expect("the call of the subagent");
    let of_agent: Vec<&Step> = steps.iter().filter(|step| step.parent() == Some(call.as_str())).collect();
    assert!(
        of_agent.iter().any(|step| matches!(&step.body, StepBody::Say { text, .. } if text == "The logs are empty.")),
        "{steps:?}"
    );
    assert!(of_agent.iter().any(|step| matches!(&step.body, StepBody::Tool(tool) if tool.target == "ls")));
    let main: Vec<&Step> = steps.iter().filter(|step| step.parent().is_none()).collect();
    assert!(main.iter().any(|step| matches!(&step.body, StepBody::Say { text, .. } if text == "Done.")));
}

/// A PNG of 3 × 2 pixels.
const IMAGE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAAAAAC4HznGAAAAC0lEQVR42mNggAAAAAgAAST8BHIAAAAASUVORK5CYII=";

#[test]
fn an_image_that_claude_read_shows_without_its_file() {
    let path = "/tmp/no-such-folder/shot.png";
    let app = App::new(Scenario::new().turn(Plays::new().read_image(path, IMAGE).read_image(path, "?")));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Look at the screenshot");
    window.end(&thread, &turn);
    let outputs: Vec<Blob> = window.replica.open[&thread]
        .steps_of(&turn)
        .filter_map(|step| if let StepBody::Tool(tool) = &step.body { tool.output.clone() } else { None })
        .collect();
    assert_eq!(outputs[1], Blob::inline(Blob::LOST_IMAGE), "these bytes are not an image");
    let [hash] = &outputs[0].images[..] else { panic!("{outputs:?}") };
    assert_eq!(outputs[0].head, "");
    let Reply::Image(image) = window.ask(Query::OutputImage { hash: hash.clone() }).unwrap() else { panic!() };
    assert_eq!((image.kind, image.size), (ImageKind::Png, Some((3, 2))));
    assert_eq!(fs::metadata(&image.shown).unwrap().len(), image.bytes);

    fs::remove_file(&image.shown).unwrap();
    let gone = window.ask(Query::OutputImage { hash: hash.clone() }).unwrap_err();
    assert_eq!(gone.code, RefusalCode::NotFound);
}

#[test]
fn a_post_of_a_subagent_is_its_own_and_claude_reads_it() {
    let share = json!({ "text": "The logs are empty." });
    let plays = Plays::new().agent("Read the logs", |agent| agent.mcp("app", "share", share.clone())).mcp(
        "app",
        "read_team",
        json!({}),
    );
    let app = App::new(Scenario::new().turn(plays));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Look");
    window.end(&thread, &turn);
    let open = &window.replica.open[&thread];
    let agent = open.steps_of(&turn).find_map(|step| match &step.body {
        StepBody::Tool(tool) if tool.verb == ToolVerb::Agent => Some(tool.call.clone()),
        _ => None,
    });
    let post = open.posts.values().find(|post| post.kind == PostKind::Fact).expect("the post of the subagent");
    assert_eq!(post.from, Member::Agent(agent.expect("the call of the subagent")));
    let read = open.steps_of(&turn).find_map(|step| match &step.body {
        StepBody::Tool(tool) if tool.name == "mcp__app__read_team" => {
            tool.output.as_ref().map(|output| output.head.clone())
        }
        _ => None,
    });
    let read = read.expect("the reply of read_team");
    assert!(read.contains("fact from Read the logs: The logs are empty."), "{read}");
}

#[test]
fn a_new_window_gets_the_thread_that_changed_last() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    let opening = Query::Opening { limit: 10 };
    assert!(window.ask(opening.clone()).is_err(), "no thread, nothing to open");
    let workspace = window.workspace("Work", &[]);
    let first = window.thread(&workspace, Vec::new());
    let second = window.thread(&workspace, Vec::new());
    let turn = window.send(&first, "one");
    window.end(&first, &turn);
    let Reply::Thread(page) = window.ask(opening).unwrap() else { panic!("a page") };
    assert_eq!(page.thread.id, first, "the thread with the last message, and not {second}");
    let says_one = page.steps.iter().any(|step| matches!(&step.body, StepBody::Say { text, .. } if text == "one"));
    assert!(says_one, "the page has the steps: {:?}", page.steps);
}

#[test]
fn a_permission_waits_for_the_user() {
    let ask = |file: &str| {
        Plays::new().ask(write_file(file, "new"), |plays| plays.say("Written."), |plays| plays.say("I stop."))
    };
    let app = App::new(Scenario::new().turn(ask("yes.txt")).turn(ask("no.txt")));
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: window.repo("nodes") }]);

    let turn = window.send(&thread, "Write it");
    let question = window.question(&thread);
    assert!(matches!(&question.kind, DecisionKind::Permission { target, .. } if target.ends_with("yes.txt")));
    window.status(&thread, ThreadStatus::Waiting);
    window.decide(&question.id, Answer::Allow { always: false }).unwrap();
    window.end(&thread, &turn);
    assert_eq!(window.story(&thread, &turn).last().unwrap(), "say Written.");
    assert!(folder.join("yes.txt").exists());
    assert_eq!(
        window.decide(&question.id, Answer::Deny { reason: None }).unwrap_err().code,
        RefusalCode::Expired,
        "an answer counts one time"
    );

    let turn = window.send(&thread, "Write another one");
    let question = window.until("a second question", |window| {
        window.replica.next_decision(&thread).filter(|next| next.id != question.id).cloned()
    });
    window.decide(&question.id, Answer::Deny { reason: Some("Not here".into()) }).unwrap();
    window.end(&thread, &turn);
    assert_eq!(window.story(&thread, &turn).last().unwrap(), "say I stop.");
    assert!(!folder.join("no.txt").exists());
}

#[test]
fn the_tools_of_the_app_reach_the_window() {
    let app = App::new(Scenario::new());
    let folder = app.repo("nodes", &[FILE]);
    app.play(
        &Scenario::new()
            .turn(Plays::new().mcp(
                "app",
                "ask_decision",
                json!({ "question": "Which one?", "choices": [
                    { "label": "Left", "detail": "The short way" }, { "label": "Right", "detail": "The long way" }] }),
            ))
            .turn(
                Plays::new()
                    .mcp("app", "open_in_face", json!({ "path": folder.join("src/a.ts"), "line": 1 }))
                    .mcp(
                        "app",
                        "propose_rule",
                        json!({ "folder": folder.join("src"), "name": "values", "text": "Keep the values small.",
                                "reason": "You asked it." }),
                    )
                    .mcp("app", "report_turn", json!({ "items": [{ "kind": "not_done", "title": "Les tests" }] })),
            ),
    );
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let thread = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);

    let turn = window.send(&thread, "Choose");
    let question = window.question(&thread);
    let DecisionKind::Question { choices, .. } = &question.kind else { panic!("{question:?}") };
    assert_eq!(choices.len(), 2);
    window.decide(&question.id, Answer::Choose { picked: vec![1], text: None }).unwrap();
    window.end(&thread, &turn);
    let received = serde_json::to_string(&window.replica.open[&thread].steps[&turn]).unwrap();
    assert!(received.contains("Right"), "Claude reads the choice: {received}");

    let turn = window.send(&thread, "Show me the file and remember it");
    let ended = window.end(&thread, &turn);
    let shown = window.until("the file in the panel", |window| {
        window.live.iter().find_map(|live| match live {
            Live::Show { target: ShowTarget::File { repo, path, line, .. }, .. } => {
                Some((repo.clone(), path.clone(), *line))
            }
            _ => None,
        })
    });
    assert_eq!(shown, (repo, "src/a.ts".into(), 1));
    assert_eq!(ended.report, [ReportItem::new(ReportKind::NotDone, "Les tests", "")]);
    let rule = window.question(&thread);
    let DecisionKind::Rule(proposed) = &rule.kind else { panic!("{rule:?}") };
    assert_eq!((proposed.folder.as_str(), proposed.covers), ("src", 1));
    let text = proposed.text.clone();
    window.decide(&rule.id, Answer::SaveRule { text }).unwrap();
    let file = folder.join(".claude/rules/values.md");
    crate::app::until("the rule on the disk", || file.exists().then_some(()));
    assert!(fs::read_to_string(file).unwrap().contains("src/**"));
}

#[test]
fn a_stop_is_quick_and_keeps_what_claude_wrote() {
    let app = App::new(Scenario::new().turn(Plays::new().say("I start.").hang()).turn(Plays::new().say("Again.")));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.until("the first text", |window| (window.story(&thread, &turn) == ["say I start."]).then_some(()));

    let start = Instant::now();
    window.command(Command::Stop { thread: thread.clone() }).unwrap();
    let ended = window.end(&thread, &turn);
    let took = start.elapsed();
    assert_eq!(ended.state, TurnState::Stopped);
    assert!(took < Duration::from_millis(600), "{took:?}");
    println!("a stop takes {took:?}");
    window.status(&thread, ThreadStatus::Idle);

    let turn = window.send(&thread, "Continue");
    assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
    assert_eq!(window.story(&thread, &turn), ["say Again."]);
}

#[test]
fn a_message_joins_the_work_or_waits_for_its_end() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::new().run("sleep 1").run("echo two").say("First."))
            .turn(Plays::on("joins").say("I read it."))
            .turn(Plays::on("later").say("Second.")),
    );
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let first = window.send(&thread, "Go");
    window.until("the first command", |window| (!window.story(&thread, &first).is_empty()).then_some(()));
    let later = window.send_when(&thread, "later", SendWhen::AfterTurn);
    let joins = window.send(&thread, "joins");
    assert_eq!(window.turn(&thread, &later).unwrap().state, TurnState::Queued);
    for turn in [&first, &joins, &later] {
        assert_eq!(window.end(&thread, turn).state, TurnState::Done);
    }
    assert!(
        window.story(&thread, &joins).contains(&"say I read it.".to_string()),
        "{:?}",
        window.story(&thread, &joins)
    );
    assert_eq!(window.story(&thread, &later), ["say Second."]);
    assert_eq!(app.claude.starts().len(), 1);
}

#[test]
fn a_message_taken_out_of_the_queue_never_leaves() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::new().run("sleep 1").say("First."))
            .turn(Plays::on("dropped").say("Wrong."))
            .turn(Plays::on("kept, with the tests").say("Second.")),
    );
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let first = window.send(&thread, "Go");
    window.until("the first command", |window| (!window.story(&thread, &first).is_empty()).then_some(()));
    let dropped = window.send_when(&thread, "dropped", SendWhen::AfterTurn);
    let kept = window.send_when(&thread, "kept", SendWhen::AfterTurn);
    window.command(Command::Queued { turn: dropped.clone(), action: QueuedAction::Remove }).unwrap();
    let edit = QueuedAction::Edit { text: "kept, with the tests".into() };
    window.command(Command::Queued { turn: kept.clone(), action: edit }).unwrap();
    window.until("the message goes", |window| window.turn(&thread, &dropped).is_none().then_some(()));

    assert_eq!(window.end(&thread, &first).state, TurnState::Done);
    assert_eq!(window.end(&thread, &kept).state, TurnState::Done);
    assert_eq!(window.story(&thread, &kept), ["say Second."]);
    assert!(window.turn(&thread, &dropped).is_none(), "Claude never read it");
}

#[test]
fn two_threads_of_one_repository_do_not_share_their_files() {
    let app = App::new(
        Scenario::new()
            .turn(Plays::on("slow").write_file("one.txt", "1").hang())
            .turn(Plays::on("other").write_file("two.txt", "2").say("Done.")),
    );
    let folder = app.repo("nodes", &[FILE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    let one = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&one, "slow");
    window.until("the first file", |window| (!window.story(&one, &turn).is_empty()).then_some(()));
    let two = window.thread(&workspace, vec![Subject::Repo { repo: repo.clone() }]);
    let turn = window.send(&two, "other");
    assert_eq!(window.end(&two, &turn).state, TurnState::Done);
    let cwd = window.until("a worktree", |window| window.replica.threads[&two].cwd.clone());
    assert!(cwd != folder && cwd.join("two.txt").exists() && !folder.join("two.txt").exists(), "{}", cwd.display());
    assert!(folder.join("one.txt").exists() && !cwd.join("one.txt").exists());
    let place = window.replica.threads[&two].place_of(&window.replica.repos[&repo]);
    let Reply::File(file) = window.ask(Query::File { repo: place, path: "two.txt".into(), rev: None }).unwrap() else {
        panic!()
    };
    assert_eq!(file.text, "2");
}

#[test]
fn a_failed_command_and_an_unknown_tool_stay_readable() {
    let app = App::new(Scenario::new().turn(Plays::new().then(run("exit 3")).tool("Teleport", json!({}), "gone")));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.end(&thread, &turn);
    let story = window.story(&thread, &turn);
    assert_eq!(story[0], "Run exit 3 Failed");
    assert!(story[1].starts_with("Other"), "{story:?}");
}

#[test]
fn the_gauges_of_the_plan_are_there_before_the_first_turn() {
    let app = App::with_settings(Scenario::new(), None);
    let mut window = app.window();
    let limits = window.until("the gauges", |window| window.replica.limits.clone());
    assert!(limits.five_hours.is_some() && limits.week.is_some(), "{limits:?}");
    assert_eq!(app.claude.starts().len(), 1, "one process reads the gauges, without the model");
}

#[test]
fn stop_all_ends_the_subagents_of_the_background_and_the_thread_goes_on() {
    let plays = Plays::new().background("Bench", |agent| agent.wait(60_000).say("Measured."), |then| then.say("Over."));
    let app = App::new(Scenario::new().turn(plays.say("Started.")));
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Measure");
    window.end(&thread, &turn);
    let agent = |window: &crate::app::Window| {
        window.replica.open[&thread].steps_of(&turn).find_map(|step| match &step.body {
            StepBody::Tool(tool) if tool.verb == ToolVerb::Agent => Some(tool.clone()),
            _ => None,
        })
    };
    window.until("the agent in the background", |window| agent(window).filter(|tool| tool.background).map(drop));
    window.command(Command::StopAgents { thread: thread.clone() }).unwrap();
    let ended = window.until("the end of the agent", |window| agent(window).filter(|tool| tool.ended_at.is_some()));
    assert_eq!((ended.state, ended.stopped), (ToolState::Failed, true));
    let asked =
        app.claude.received().into_iter().filter(|line| line.pointer("/request/subtype") == Some(&json!("stop_task")));
    assert_eq!(asked.count(), 1);
}
