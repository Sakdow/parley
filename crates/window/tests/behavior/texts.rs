//! The texts that the app writes: the changes of the user, for all the repositories or for one.

use protocol::{Command, PromptInfo, Query, Reply};
use stage::Stage;
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::prelude::{ElementId, Look};
use window::client::Ask as _;

const LOAD: Duration = Duration::from_millis(400);
const ANSWER: Duration = Duration::from_millis(60);
const PAGES: &str = "atelier/pages";

fn open(name: &str) -> Stage {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == name).expect("the screen exists");
    let mut stage = screen.open(Look::default()).expect("the screen opens");
    stage.wait(LOAD);
    stage
}

/// The click, then the answer of the engine.
fn click(stage: &mut Stage, id: impl Into<ElementId>) {
    stage.click(id);
    stage.wait(ANSWER);
}

fn press(stage: &mut Stage, key: &str) {
    stage.press(key);
    stage.wait(ANSWER);
}

fn segment(id: &'static str, index: u64) -> ElementId {
    ElementId::NamedInteger(id.into(), index)
}

/// What the engine has for a text.
fn saved(stage: &mut Stage, key: &str) -> PromptInfo {
    let found = Rc::new(RefCell::new(None));
    stage.update(|cx| {
        let (answer, found) = (cx.ask(Query::Prompts), found.clone());
        cx.spawn(async move |_| *found.borrow_mut() = answer.await.ok()).detach();
    });
    stage.wait(ANSWER);
    let Some(Reply::Prompts(prompts)) = found.take() else { panic!("the engine gives the texts") };
    prompts.into_iter().find(|prompt| prompt.key == key).expect("the text exists")
}

fn label(stage: &mut Stage, id: impl Into<ElementId>) -> String {
    stage.find(id).and_then(|found| found.label().map(Into::into)).unwrap_or_default()
}

/// Writes in place of the whole text.
fn replace(stage: &mut Stage, text: &str) {
    stage.click("text");
    stage.press("ctrl-a");
    stage.write(text);
}

#[test]
fn a_text_of_the_user_takes_the_place_of_the_original() {
    let mut stage = open("texts");
    click(&mut stage, "prompt-message");
    assert_eq!(saved(&mut stage, "message").general, None);
    replace(&mut stage, "Voici ma demande : {{text}}");
    assert!(label(&mut stage, "prompt-message").ends_with("unsaved"));
    assert_eq!(saved(&mut stage, "message").general, None, "nothing is saved while the user types");
    press(&mut stage, "ctrl-s");
    assert_eq!(saved(&mut stage, "message").general.as_deref(), Some("Voici ma demande : {{text}}"));
    assert!(label(&mut stage, "prompt-message").ends_with("edited"));
    assert!(stage.find("cancel").is_none(), "the text on the screen is the saved one");
}

#[test]
fn a_problem_says_its_line_and_blocks_the_save() {
    let mut stage = open("texts-problem");
    assert_eq!(label(&mut stage, "problem"), "Line 1: no value named “lang”");
    press(&mut stage, "ctrl-s");
    assert_eq!(saved(&mut stage, "message").general, None);
    click(&mut stage, "problem");
    stage.write("{{text}}");
    assert!(stage.find("problem").is_none(), "the click selected the wrong value, so the new one is in its place");
    press(&mut stage, "ctrl-s");
    assert!(saved(&mut stage, "message").general.is_some_and(|text| text.starts_with("Answer in {{text}}.")));
}

#[test]
fn a_click_on_a_value_writes_it_at_the_caret() {
    let mut stage = open("texts-missing");
    assert_eq!(label(&mut stage, "text-note"), "Missing {{message}}: review message");
    stage.write(" ");
    click(&mut stage, ("value", 0usize));
    stage.write(" Merci.");
    assert_eq!(label(&mut stage, "text-note"), "");
    press(&mut stage, "ctrl-s");
    assert_eq!(saved(&mut stage, "shorten").general.as_deref(), Some("Write less. {{message}} Merci."));
}

#[test]
fn the_original_text_comes_back_only_after_the_save() {
    let mut stage = open("texts-own");
    click(&mut stage, "revert");
    assert!(saved(&mut stage, "shorten").general.is_some(), "a wrong click loses nothing");
    click(&mut stage, "cancel");
    assert!(stage.find("revert").is_some(), "the text of the user is back");
    click(&mut stage, "revert");
    click(&mut stage, "save");
    assert_eq!(saved(&mut stage, "shorten").general, None);
    assert!(stage.find("revert").is_none());
}

#[test]
fn a_text_that_is_not_saved_waits_for_the_user() {
    let mut stage = open("texts-draft");
    assert!(label(&mut stage, "prompt-shorten").ends_with("unsaved"));
    click(&mut stage, "prompt-shorten");
    press(&mut stage, "ctrl-s");
    let text = saved(&mut stage, "shorten").general.expect("a text of the user");
    assert!(text.starts_with("Keep the tone of the message."));
    assert_eq!(saved(&mut stage, "review").general, None, "the other text is still a draft");
    assert!(label(&mut stage, "prompt-review").ends_with("unsaved"));
}

#[test]
fn a_repository_has_its_own_text() {
    let mut stage = open("texts-repo-new");
    assert!(!saved(&mut stage, "review").repos.contains_key(PAGES));
    stage.click("text");
    stage.press("ctrl-end");
    stage.write("Ici, une page vide est normale.");
    press(&mut stage, "ctrl-s");
    let review = saved(&mut stage, "review");
    assert_eq!(review.general, None, "the other repositories do not change");
    assert_eq!(review.repos[PAGES], "{{general}}\nIci, une page vide est normale.");

    click(&mut stage, "revert");
    click(&mut stage, "save");
    let review = saved(&mut stage, "review");
    assert!(!review.repos.contains_key(PAGES), "the repository follows the text of all the others again");
    assert_eq!(review.repos.len(), 1);
}

#[test]
fn the_texts_for_the_app_itself_have_no_repository() {
    let mut stage = open("texts-repo");
    stage.reach("prompts", "prompt-study");
    click(&mut stage, "prompt-study");
    assert!(stage.find("scope").is_none(), "the app does not read such a text");
    stage.scroll("prompts", -100.);
    click(&mut stage, "prompt-review");
    stage.click("text");
    stage.press("ctrl-home");
    stage.write("Vite. ");
    press(&mut stage, "ctrl-s");
    let review = saved(&mut stage, "review");
    assert!(review.repos["atelier/nodes"].starts_with("Vite. "), "the repository is still the one that the user chose");
    assert_eq!(review.general, None);
}

#[test]
fn the_differences_show_then_the_text_comes_back() {
    let mut stage = open("texts-own");
    assert!(stage.find("text").is_some());
    click(&mut stage, segment("text-view", 1));
    assert!(stage.find("diff").is_some() && stage.find("text").is_none());
    click(&mut stage, "revert");
    assert!(stage.find("text").is_some(), "there is no difference to show any more");
}

#[test]
fn the_keyboard_is_enough_to_change_a_text() {
    let mut stage = open("texts");
    click(&mut stage, "prompt-review");
    press(&mut stage, "down");
    press(&mut stage, "up");
    assert_eq!(stage.find("prompt-review").and_then(|row| row.selected()), Some(true));
    press(&mut stage, "enter");
    stage.press("ctrl-home");
    stage.write("Dis d’abord ce qui bloque.\n");
    press(&mut stage, "escape");
    press(&mut stage, "down");
    assert_eq!(stage.find("prompt-review").and_then(|row| row.selected()), Some(false), "Escape leaves the editor");
    press(&mut stage, "up");
    press(&mut stage, "ctrl-s");
    assert!(saved(&mut stage, "review").general.is_some_and(|text| text.starts_with("Dis d’abord")));
}

#[test]
fn a_change_outside_the_app_never_takes_the_words_of_the_user() {
    let mut stage = open("texts-moved");
    assert!(label(&mut stage, "text-note").starts_with("Changed outside the app"));
    press(&mut stage, "ctrl-s");
    let text = saved(&mut stage, "shorten").general.expect("a text of the user");
    assert!(text.starts_with("Keep the tone of the message."));

    let other = Command::SavePrompt { key: "shorten".into(), repo: None, text: "Coupe : {{message}}".into() };
    stage.update(|cx| cx.command(other));
    stage.wait(ANSWER);
    stage.wait(ANSWER);
    assert!(!label(&mut stage, "text-note").contains("outside the app"));
    stage.click("text");
    stage.press("ctrl-end");
    stage.write(" !");
    press(&mut stage, "ctrl-s");
    assert_eq!(saved(&mut stage, "shorten").general.as_deref(), Some("Coupe : {{message}} !"));
}

#[test]
fn the_page_says_why_the_texts_are_not_there() {
    let mut stage = open("texts-failed");
    assert!(stage.find("again").is_some());
    assert!(stage.find("prompts").is_none());
}
