#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use protocol::{fixtures::*, *};
use serde_json::json;
use std::time::{Duration, Instant};
use store::{Blobs, Store, limits};

const BUILD: &str = "2026.12.18.1";

/// The columns that the migrations after version 3 add, so a test can bring a database back before them.
const BEFORE_VERSION_4: &str = "ALTER TABLE object DROP COLUMN build;
    ALTER TABLE turn DROP COLUMN build;
    ALTER TABLE step DROP COLUMN build;";

fn open() -> (tempfile::TempDir, Store) {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open(folder.path(), BUILD).unwrap();
    (folder, store)
}

fn say(id: &str, turn: &Turn, index: u32, text: &str) -> Change {
    Change::Step(Step {
        id: id.into(),
        thread: turn.thread.clone(),
        turn: turn.id.clone(),
        index,
        at: Timestamp(0),
        body: StepBody::Say { text: text.into(), parent: None },
    })
}

#[test]
fn a_new_start_reads_the_same_objects() {
    let (folder, mut store) = open();
    let thread = thread("a");
    let running = Turn { state: TurnState::Running, ..turn("t2", &thread, 1) };
    let changes = [
        Change::Settings(Settings { contrast: 1.2, ..Settings::default() }.into()),
        Change::Repo(repo("r", "/code/r")),
        Change::Thread(thread.clone()),
        Change::Turn(turn("t1", &thread, 0)),
        Change::Turn(running.clone()),
        say("s", &running, 0, "Hello"),
        Change::Decision(decision("d", &thread)),
        Change::Pull(Box::new(pull("p"))),
    ];
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    drop(store);

    let store = Store::open(folder.path(), BUILD).unwrap();
    let loaded = store.reader().unwrap().load().unwrap();
    assert!(loaded.contains(&Change::Decision(decision("d", &thread))));
    assert!(loaded.contains(&Change::Turn(running)));
    assert!(!loaded.iter().any(|c| matches!(c, Change::Turn(t) if t.id.as_str() == "t1")), "only the last turn");
    assert!(loaded.iter().any(|c| matches!(c, Change::Settings(s) if s.contrast == 1.2)));
}

#[test]
fn a_new_start_reads_the_messages_that_a_stop_held() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let held =
        |id: &str, index| Change::Turn(Turn { state: TurnState::Stopped, sent: false, ..turn(id, &thread, index) });
    let first = Change::Turn(turn("t1", &thread, 0));
    let changes = [Change::Thread(thread.clone()), first.clone(), held("t2", 1), held("t3", 2)];
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    let loaded = store.reader().unwrap().load().unwrap();
    assert!(loaded.contains(&held("t2", 1)) && loaded.contains(&held("t3", 2)));
    assert!(!loaded.contains(&first), "Claude had this one");
}

#[test]
fn a_todo_comes_back_until_the_user_deletes_it() {
    let (_folder, mut store) = open();
    let day = Day::new(2026, 12, 31);
    let todo = Todo { text: "On the phone".into(), day, thread: Some("t".into()), ..todo("one") };
    store.commit(Timestamp(1), None, &[Change::Todo(todo.clone())], &[]).unwrap();
    assert_eq!(store.reader().unwrap().load().unwrap(), [Change::Todo(todo)]);
    store.commit(Timestamp(2), None, &[Change::TodoGone("one".into())], &[]).unwrap();
    assert!(store.reader().unwrap().load().unwrap().is_empty());
}

#[test]
fn a_closed_decision_leaves_the_start() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let open = decision("d", &thread);
    store.commit(Timestamp(1), None, &[Change::Decision(open.clone())], &[]).unwrap();
    let closed = Decision { answer: Some(Answer::Dismiss), ..open };
    store.commit(Timestamp(2), None, &[Change::Decision(closed)], &[]).unwrap();
    assert!(store.reader().unwrap().load().unwrap().is_empty());
}

#[test]
fn a_receipt_comes_back() {
    let (_folder, mut store) = open();
    let command = CommandId::from("c");
    assert_eq!(store.receipt(&command).unwrap(), None);
    let result = Err(Refusal::new(RefusalCode::NotFound, "gone"));
    store.commit(Timestamp(1), Some((&command, &result)), &[], &[]).unwrap();
    assert_eq!(store.receipt(&command).unwrap(), Some(result));
}

#[test]
fn effects_stay_until_they_end() {
    let (folder, mut store) = open();
    let commit = store.commit(Timestamp(1), None, &[], &[json!({ "a": 1 }), json!({ "b": 2 })]).unwrap();
    store.effect_done(commit.effects[0]).unwrap();
    drop(store);
    let store = Store::open(folder.path(), BUILD).unwrap();
    assert_eq!(store.pending_effects().unwrap(), [(commit.effects[1], json!({ "b": 2 }))]);
}

#[test]
fn the_journal_lets_a_window_catch_up() {
    let (_folder, mut store) = open();
    for index in 0..5 {
        let thread = thread(&format!("a{index}"));
        store.commit(Timestamp(index), None, &[Change::Thread(thread)], &[]).unwrap();
    }
    let last = store.last_seq().unwrap();
    let reader = store.reader().unwrap();
    assert_eq!(reader.since(last - 2, last).unwrap().unwrap().len(), 2);
    assert_eq!(reader.since(last, last).unwrap(), Some(Vec::new()));
    assert_eq!(reader.since(last + 10, last).unwrap(), None, "a position from another database");
}

#[test]
fn the_purge_keeps_the_objects_and_tells_a_late_window() {
    let (_folder, mut store) = open();
    store.commit(Timestamp(0), None, &[Change::Thread(thread("a"))], &[]).unwrap();
    let now = Timestamp(0) + limits::JOURNAL_AGE + Duration::from_secs(1);
    store.commit(now, None, &[Change::Thread(thread("b"))], &[]).unwrap();
    assert_eq!(store.purge(now).unwrap().journal, 1);
    let reader = store.reader().unwrap();
    assert_eq!(reader.since(0, store.last_seq().unwrap()).unwrap(), None);
    assert_eq!(reader.load().unwrap().len(), 2);
}

#[test]
fn a_page_has_the_last_turns_and_says_if_there_are_more() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let turns: Vec<Turn> = (0..10).map(|i| turn(&format!("t{i}"), &thread, i)).collect();
    let mut changes = vec![Change::Thread(thread.clone())];
    for (i, turn) in turns.iter().enumerate() {
        changes.push(Change::Turn(turn.clone()));
        changes.push(say(&format!("s{i}"), turn, 0, "ok"));
    }
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    let reader = store.reader().unwrap();
    let last = reader.thread_page(thread.clone(), None, 4).unwrap();
    assert_eq!(last.turns.iter().map(|t| t.index).collect::<Vec<_>>(), [6, 7, 8, 9]);
    assert_eq!(last.steps.len(), 4);
    assert!(last.more);
    let first = reader.thread_page(thread, Some(4), 4).unwrap();
    assert_eq!(first.turns[0].index, 0);
    assert!(!first.more);
}

#[test]
fn the_turns_around_a_point_skip_the_gaps_and_the_other_threads() {
    let (_folder, mut store) = open();
    let (a, b) = (thread("a"), thread("b"));
    let mut changes = vec![Change::Thread(a.clone()), Change::Thread(b.clone())];
    changes.extend([0, 1, 3, 4, 6].map(|i| Change::Turn(turn(&format!("a{i}"), &a, i))));
    changes.push(Change::Turn(turn("b2", &b, 2)));
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    let reader = store.reader().unwrap();
    let indexes = |turns: Vec<Turn>| turns.iter().map(|turn| turn.index).collect::<Vec<_>>();
    assert_eq!(indexes(reader.turns_from(&a.id, 2).unwrap()), [3, 4, 6]);
    assert_eq!(indexes(reader.turns_before(&a.id, 4, 2).unwrap()), [3, 1], "the last one first");
    assert_eq!(indexes(reader.turns_before(&a.id, 0, 8).unwrap()), Vec::<u32>::new());
}

#[test]
fn a_thread_that_goes_takes_its_rows() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let turn = turn("t", &thread, 0);
    let changes = [Change::Thread(thread.clone()), Change::Turn(turn.clone()), say("s", &turn, 0, "secret")];
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    store.commit(Timestamp(2), None, &[Change::ThreadGone(thread.id)], &[]).unwrap();
    let reader = store.reader().unwrap();
    assert_eq!(reader.count("turn").unwrap() + reader.count("step").unwrap(), 0);
    assert!(reader.search("secret", 10).unwrap().is_empty());
}

#[test]
fn a_message_that_never_left_goes_with_its_words() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let kept = turn("t1", &thread, 0);
    let queued = Turn { text: "rename the column".into(), ..turn("t2", &thread, 1) };
    let changes = [Change::Thread(thread.clone()), Change::Turn(kept), Change::Turn(queued.clone())];
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    store.commit(Timestamp(2), None, &[Change::TurnGone(thread.id, queued.id)], &[]).unwrap();
    let reader = store.reader().unwrap();
    assert_eq!(reader.count("turn").unwrap(), 1);
    assert!(reader.search("column", 10).unwrap().is_empty());
}

#[test]
fn search_finds_words_without_accents_and_incomplete() {
    let (_folder, mut store) = open();
    let one = Thread { title: "Réparer la recherche".into(), ..thread("a") };
    let two = thread("b");
    let turn = turn("t", &two, 0);
    let changes = [
        Change::Thread(one),
        Change::Thread(two),
        Change::Turn(turn.clone()),
        say("s", &turn, 0, "The table is locked during the migration"),
    ];
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    let reader = store.reader().unwrap();
    let ids = |text: &str| -> Vec<String> {
        reader.search(text, 10).unwrap().into_iter().map(|f| f.thread.to_string()).collect()
    };
    assert_eq!(ids("reparer rech"), ["a"]);
    assert_eq!(ids("locked migr"), ["b"]);
    assert!(ids("\"; DROP TABLE").is_empty());
}

#[test]
fn the_answered_questions_come_in_pages_with_the_last_answer_first() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let answered = |id: &str, at: i64| Decision {
        answer: Some(Answer::Dismiss),
        answered_at: Some(Timestamp(at)),
        ..decision(id, &thread)
    };
    let elsewhere = Decision { workspace: "other".into(), ..answered("far", 9) };
    let changes = [answered("old", 1), answered("mid", 2), answered("new", 3), elsewhere, decision("waits", &thread)];
    store.commit(Timestamp(9), None, &changes.map(Change::Decision), &[]).unwrap();
    let reader = store.reader().unwrap();
    let ids = |before: Option<i64>, limit: u32, wanted: fn(&Decision) -> bool| {
        let found = reader.questions(&thread.workspace, before.map(Timestamp), limit, wanted).unwrap();
        found.into_iter().map(|one| one.id.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(ids(None, 2, |_| true), ["new", "mid"]);
    assert_eq!(ids(Some(2), 2, |_| true), ["old"], "the next page starts after the last one");
    assert_eq!(ids(None, 1, |one| one.id.as_str() != "new"), ["mid"], "a page holds only the wanted ones");
}

#[test]
fn a_huge_step_is_cut() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let turn = turn("t", &thread, 0);
    let changes = [Change::Turn(turn.clone()), say("s", &turn, 0, &"é".repeat(200_000))];
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    let page = store.reader().unwrap().thread_page(thread, None, 1).unwrap();
    let StepBody::Say { text, .. } = &page.steps[0].body else { panic!("a text") };
    assert!(text.len() <= limits::STEP_BYTES && text.ends_with('…'));
}

#[test]
fn a_long_output_goes_to_a_file() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = Blobs::new(folder.path());
    assert_eq!(blobs.keep("short").unwrap().hash, None);
    let long = "line\n".repeat(10_000);
    let blob = blobs.keep(&long).unwrap();
    assert_eq!(blobs.keep(&long).unwrap(), blob, "the same output is stored one time");
    let hash = blob.hash.unwrap();
    assert_eq!(blobs.read(&hash).unwrap(), long);
    assert!(blobs.read("../../etc/passwd").is_err());
    assert_eq!(blobs.purge(Timestamp::now(), Duration::from_secs(60)).unwrap(), 0);
    let later = Timestamp::now() + Duration::from_secs(65);
    assert_eq!(blobs.purge(later, Duration::from_secs(60)).unwrap(), 1);
    assert!(blobs.read(&hash).is_err());
}

#[test]
fn an_image_goes_to_a_file_with_all_its_bytes_or_not_at_all() {
    let folder = tempfile::tempdir().unwrap();
    let blobs = Blobs::new(folder.path());
    let hash = blobs.keep_image(b"\x89PNG\xff").unwrap().unwrap();
    let (path, bytes) = blobs.read_image(&hash).unwrap();
    assert_eq!(bytes, b"\x89PNG\xff");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(blobs.read_image("../../etc/passwd").is_err());
    assert_eq!(blobs.keep_image(&vec![0; limits::IMAGE_BYTES + 1]).unwrap(), None);
    let later = Timestamp::now() + Duration::from_secs(65);
    assert_eq!(blobs.purge(later, Duration::from_secs(60)).unwrap(), 1);
    assert!(blobs.read_image(&hash).is_err());
}

#[test]
fn an_output_above_the_limit_says_that_it_is_cut() {
    let folder = tempfile::tempdir().unwrap();
    let blob = Blobs::new(folder.path()).keep(&"x".repeat(limits::BLOB_BYTES + 10)).unwrap();
    assert!(blob.cut);
    assert_eq!(blob.bytes as usize, limits::BLOB_BYTES + 10);
}

#[test]
fn a_thread_of_ten_thousand_steps_opens_fast() {
    let (_folder, mut store) = open();
    let thread = thread("a");
    let mut changes = vec![Change::Thread(thread.clone())];
    for t in 0..100 {
        let turn = turn(&format!("t{t}"), &thread, t);
        changes.push(Change::Turn(turn.clone()));
        changes.extend((0..100).map(|s| say(&format!("s{t}-{s}"), &turn, s, "A sentence of a usual length.")));
    }
    store.commit(Timestamp(1), None, &changes, &[]).unwrap();
    let reader = store.reader().unwrap();
    let start = Instant::now();
    let page = reader.thread_page(thread, None, 20).unwrap();
    let took = start.elapsed();
    println!("page of {} steps in {took:?}", page.steps.len());
    assert!(took < Duration::from_millis(200), "{took:?}");
}

#[test]
fn a_database_of_version_one_loses_the_objects_that_nothing_reads() {
    let (folder, mut store) = open();
    let thread = Thread { subjects: vec![Subject::Repo { repo: "repo_r".into() }], ..thread("a") };
    store.commit(Timestamp(1), None, &[Change::Thread(thread.clone())], &[]).unwrap();
    drop(store);
    let path = folder.path().join("state.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    let id = thread.id.as_str();
    conn.execute_batch(&format!(
        r#"{BEFORE_VERSION_4} PRAGMA user_version = 1;
        UPDATE object SET data = CAST(REPLACE(CAST(data AS TEXT), '"subjects":[', '"subjects":["production",') AS BLOB)
            WHERE kind = 'thread';
        INSERT INTO object VALUES ('evidence', 'ev_1', '{id}', CAST('{{}}' AS BLOB));
        INSERT INTO object VALUES ('decision_closed', 'de_1', '', CAST('{{"kind":{{"tool_class":{{"tool":"x"}}}}}}' AS BLOB));
        INSERT INTO wording (object, thread, text) VALUES ('ev_1', '{id}', 'old proof');"#
    ))
    .unwrap();
    drop(conn);

    let store = Store::open(folder.path(), BUILD).unwrap();
    let loaded = store.reader().unwrap().load().unwrap();
    assert!(loaded.contains(&Change::Thread(thread)), "an unknown subject is skipped");
    let conn = rusqlite::Connection::open(&path).unwrap();
    let count = |sql: &str| conn.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(count("SELECT count(*) FROM object WHERE kind != 'thread'"), 0);
    assert_eq!(count("SELECT count(*) FROM wording WHERE object = 'ev_1'"), 0);
    assert_eq!(count("SELECT count(*) FROM journal"), 0);
}

#[test]
fn a_database_of_version_two_gives_its_threads_a_mode_that_exists() {
    let (folder, mut store) = open();
    let thread = thread("a");
    store.commit(Timestamp(1), None, &[Change::Thread(thread.clone())], &[]).unwrap();
    drop(store);
    let path = folder.path().join("state.db");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(&format!(
        r#"{BEFORE_VERSION_4} PRAGMA user_version = 2;
        UPDATE object SET data = CAST(REPLACE(CAST(data AS TEXT), '"mode":"auto"', '"mode":"read_only"') AS BLOB)
            WHERE kind = 'thread';"#,
    ))
    .unwrap();
    drop(conn);

    let store = Store::open(folder.path(), BUILD).unwrap();
    let loaded = store.reader().unwrap().load().unwrap();
    assert!(loaded.contains(&Change::Thread(Thread { mode: Mode::Auto, ..thread })));
}

/// Sets the data of a row as another program writes it.
fn written_by_another_program(folder: &std::path::Path, sql: &str) {
    let conn = rusqlite::Connection::open(folder.join("state.db")).unwrap();
    conn.execute_batch(sql).unwrap();
}

fn stored(folder: &std::path::Path, sql: &str) -> (serde_json::Value, Option<String>) {
    let conn = rusqlite::Connection::open(folder.join("state.db")).unwrap();
    let (data, build) =
        conn.query_row(sql, [], |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Option<String>>(1)?))).unwrap();
    (serde_json::from_slice(&data).unwrap(), build)
}

#[test]
fn a_row_of_another_program_keeps_the_fields_that_this_one_does_not_know() {
    let (folder, mut store) = open();
    let thread = thread("a");
    let turn = turn("t1", &thread, 0);
    store.commit(Timestamp(1), None, &[Change::Thread(thread.clone()), Change::Turn(turn.clone())], &[]).unwrap();
    let object = "SELECT data, build FROM object WHERE kind = 'thread'";
    assert_eq!(stored(folder.path(), object).1.as_deref(), Some(BUILD));
    written_by_another_program(
        folder.path(),
        r#"UPDATE object SET build = '2027.1.1.1',
            data = CAST(json_set(CAST(data AS TEXT), '$.colour', 'blue') AS BLOB) WHERE kind = 'thread';
        UPDATE turn SET build = '2027.1.1.1', data = CAST(json_set(CAST(data AS TEXT), '$.cost', 3) AS BLOB);"#,
    );

    let renamed = Thread { title: "Renamed".into(), ..thread };
    let done = Turn { text: "Done".into(), ..turn };
    store.commit(Timestamp(2), None, &[Change::Thread(renamed), Change::Turn(done)], &[]).unwrap();
    let (data, build) = stored(folder.path(), object);
    assert_eq!((data["title"].as_str(), data["colour"].as_str(), build), (Some("Renamed"), Some("blue"), None));
    let (data, build) = stored(folder.path(), "SELECT data, build FROM turn");
    assert_eq!((data["text"].as_str(), data["cost"].as_i64(), build), (Some("Done"), Some(3), None));
}

#[test]
fn a_row_that_this_program_cannot_read_is_set_aside() {
    let (folder, mut store) = open();
    store.commit(Timestamp(1), None, &[Change::Thread(thread("a"))], &[]).unwrap();
    written_by_another_program(
        folder.path(),
        r#"INSERT INTO object (kind, id, parent, data) VALUES ('thread', 'th_new', 'ws', CAST('{"id":"th_new","kind":{"future":{}}}' AS BLOB));
        INSERT INTO journal (at, data) VALUES (2, CAST('[{"future":{}}]' AS BLOB));"#,
    );
    let reader = store.reader().unwrap();
    let loaded = reader.load().unwrap();
    assert_eq!(loaded, [Change::Thread(thread("a"))]);
    let last = store.last_seq().unwrap();
    assert_eq!(reader.since(last - 2, last).unwrap(), None, "the window takes the whole state");
}
