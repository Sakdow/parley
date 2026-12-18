//! « Contexte du dossier »: the rules that Claude reads there, and those that the user accepts, corrects or writes.

mod common;

use common::*;
use protocol::{Answer, DecisionId, LayerKind, Query, Reply};
use stage::Stage;
use std::{cell::RefCell, rc::Rc};
use window::client::Ask as _;

fn ask(stage: &mut Stage, query: Query) -> Reply {
    let found = Rc::new(RefCell::new(None));
    let slot = found.clone();
    stage.update(|cx| {
        let answer = cx.ask(query);
        cx.spawn(async move |_| *slot.borrow_mut() = Some(answer.await)).detach();
    });
    stage.wait(ANSWER);
    found.take().expect("an answer").expect("the question is right")
}

fn disk(stage: &mut Stage, path: &str) -> String {
    match ask(stage, Query::File { repo: "repo_nodes".into(), path: path.into(), rev: None }) {
        Reply::File(file) => file.text,
        other => panic!("{other:?}"),
    }
}

fn answer(stage: &mut Stage, decision: &str) -> Option<Answer> {
    replica(stage, |replica| replica.decisions.get(&DecisionId::from(decision)).and_then(|one| one.answer.clone()))
}

#[test]
fn the_user_changes_the_proposed_rule_then_saves_it() {
    let mut stage = open("folder");
    assert!(label(&mut stage, ("layer", 2usize)).contains("Proposée par Claude"));
    stage.click(("draft", 0usize));
    stage.press("ctrl-end");
    stage.write(" Always.");
    stage.click("save-rule");
    stage.wait(EFFECT);

    let saved = answer(&mut stage, "dec_rule");
    assert!(matches!(&saved, Some(Answer::SaveRule { text }) if text.ends_with(" Always.")));
    assert!(disk(&mut stage, ".claude/rules/search.md").ends_with(" Always."));
    assert!(!is_there(&mut stage, ("draft", 0usize)), "nothing waits for the user");
    assert!(label(&mut stage, ("layer", 2usize)).contains("search/**"), "the rule is one of the folder");
}

#[test]
fn a_refused_rule_leaves_the_folder() {
    let mut stage = open("folder");
    stage.click("refuse-rule");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "dec_rule"), Some(Answer::Dismiss));
    assert!(!is_there(&mut stage, ("layer", 2usize)));
    assert!(is_there(&mut stage, "ask-rule"));
}

#[test]
fn a_wrong_line_is_corrected_in_its_file() {
    let mut stage = open("folder-wrong");
    stage.click("fix-line");
    stage.wait(EFFECT);
    assert_eq!(answer(&mut stage, "dec_stale"), None, "the line did not change yet");

    stage.click(("draft", 0usize));
    stage.press("ctrl-a");
    stage.write("- A test stands beside its file: `db.ts` and `db.test.ts`.");
    stage.click("fix-line");
    stage.wait(EFFECT);
    let text = disk(&mut stage, "CLAUDE.md");
    assert!(text.contains("`db.test.ts`.") && !text.contains("db.spec.ts"));
}

#[test]
fn claude_proposes_a_rule_when_the_user_asks() {
    let mut stage = open("folder-none");
    stage.click("ask-rule");
    stage.wait(ANSWER);
    let asked = replica(&mut stage, |replica| {
        replica.open[&"th_bug".into()].turns.values().any(|turn| turn.text.contains("`credentials`"))
    });
    assert!(asked, "the request is a message of the thread");
    assert!(!is_there(&mut stage, "ask-rule"), "one click is one request");
}

#[test]
fn the_user_writes_a_rule_for_one_folder() {
    let mut stage = open("folder-none");
    stage.click("write-rule");
    stage.wait(EFFECT);
    assert!(label(&mut stage, "path").starts_with(".claude/rules/credentials.md"));
    stage.write("Never print a secret.");
    stage.press("ctrl-s");
    stage.wait(EFFECT);
    let text = disk(&mut stage, ".claude/rules/credentials.md");
    assert_eq!(text, "---\npaths:\n  - \"credentials/**\"\n---\n\n- Never print a secret.\n");
}

#[test]
fn a_rule_opens_its_file() {
    let mut stage = open("folder-rule");
    let context = ask(&mut stage, Query::FolderContext { repo: "repo_nodes".into(), folder: "songs".into() });
    let Reply::FolderContext(context) = context else { panic!("{context:?}") };
    assert!(matches!(context.layers[2].kind, LayerKind::Pattern { .. }));
    stage.click(("layer", 2usize));
    stage.wait(EFFECT);
    assert!(label(&mut stage, "path").starts_with(".claude/rules/songs.md"));
}
