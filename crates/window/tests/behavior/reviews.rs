//! The Reviews page, a pasted link and the launch of a review.

use protocol::{Command, Objective, PromptInfo, PullId, Query, Reply, ReviewStage, Settings};
use stage::Stage;
use std::{cell::RefCell, rc::Rc, time::Duration};
use ui::prelude::{ElementId, Look};
use window::client::Ask as _;

const LOAD: Duration = Duration::from_millis(500);
const ANSWER: Duration = Duration::from_millis(60);
const LINK: &str = "https://git.atelier.test/atelier/pages/pulls/42";

fn open(name: &str) -> Stage {
    let screen = window::screens::all().into_iter().find(|screen| screen.name == name).expect("the screen exists");
    screen.open(Look::default()).expect("the screen opens")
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

fn titles(stage: &mut Stage) -> Vec<String> {
    let pull = PullId::from("pr_7");
    stage.update(|cx| cx.replica().objectives_of(&pull).into_iter().map(|one| one.title.clone()).collect())
}

fn last(stage: &mut Stage, pull: &str) -> Objective {
    let pull = PullId::from(pull);
    stage.update(|cx| cx.replica().objectives_of(&pull).last().map(|one| (*one).clone())).expect("an objective")
}

fn set(stage: &mut Stage, change: impl FnOnce(&mut Settings)) {
    stage.update(|cx| {
        let mut settings = cx.replica().settings.clone();
        change(&mut settings);
        cx.command(Command::UpdateSettings(settings.into()));
    });
    stage.wait(ANSWER);
}

fn hidden(stage: &mut Stage) -> Vec<String> {
    stage.update(|cx| cx.replica().settings.review.hidden.clone())
}

fn label(stage: &mut Stage, id: impl Into<ElementId>) -> String {
    stage.find(id).and_then(|found| found.label().map(Into::into)).unwrap_or_default()
}

/// The text of the reviews, as the engine has it.
fn saved(stage: &mut Stage) -> PromptInfo {
    let found = Rc::new(RefCell::new(None));
    stage.update(|cx| {
        let (answer, found) = (cx.ask(Query::Prompts), found.clone());
        cx.spawn(async move |_| *found.borrow_mut() = answer.await.ok()).detach();
    });
    stage.wait(ANSWER);
    let Some(Reply::Prompts(prompts)) = found.take() else { panic!("the engine gives the texts") };
    prompts.into_iter().find(|prompt| prompt.key == "review").expect("the text exists")
}

fn segment(id: &'static str, index: u64) -> ElementId {
    ElementId::NamedInteger(id.into(), index)
}

#[test]
fn the_arrows_then_enter_open_a_pull_request() {
    let mut stage = open("reviews");
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "up");
    press(&mut stage, "enter");
    stage.wait(LOAD);
    assert!(stage.find("pulls").is_none(), "the page of the pull request is open");
    assert!(stage.find(segment("pull-view", 0)).is_some());
}

#[test]
fn the_search_and_the_repository_filter_the_list() {
    let mut stage = open("reviews");
    assert!(stage.find("pull-pr_7").is_some() && stage.find("pull-pr_12").is_some());
    stage.write("#7");
    assert!(stage.find("pull-pr_7").is_some());
    assert!(stage.find("pull-pr_12").is_none());
    press(&mut stage, "escape");
    assert!(stage.find("pull-pr_12").is_some(), "Escape gives the whole list back");

    let repo = stage.update(|cx| cx.replica().pulls[&PullId::from("pr_7")].slug.clone());
    click(&mut stage, segment("repo", 1));
    let shown = |stage: &mut Stage| {
        let all: Vec<_> = stage.update(|cx| cx.replica().pulls.values().cloned().collect());
        all.into_iter().filter(|pull| stage.find(format!("pull-{}", pull.id)).is_some()).collect::<Vec<_>>()
    };
    let only = shown(&mut stage);
    assert!(!only.is_empty() && only.iter().all(|pull| pull.slug == only[0].slug), "one repository stays");
    click(&mut stage, segment("repo", 0));
    assert!(shown(&mut stage).iter().any(|pull| pull.slug == repo));
    assert!(shown(&mut stage).len() > only.len());
}

#[test]
fn a_pasted_link_opens_its_pull_request() {
    let mut stage = open("reviews-link");
    assert!(stage.find("watch").is_some(), "nothing starts before the user asks");
    assert!(stage.update(|cx| cx.replica().pulls.values().all(|pull| pull.url != LINK)));
    press(&mut stage, "enter");
    stage.wait(LOAD);
    stage.wait(LOAD);
    assert!(stage.update(|cx| cx.replica().pulls.values().any(|pull| pull.url == LINK)));
    assert!(stage.find("overview").is_some(), "the page of the pull request is open");
}

#[test]
fn a_bad_link_says_why_on_the_page() {
    let mut stage = open("reviews-link-failed");
    let row = stage.find("pasted").expect("the row of the link stays");
    assert!(row.label().is_some_and(|label| label.contains("Gitea ne la trouve pas")), "{row:?}");
    assert!(stage.find("watch").is_some(), "the user can try again");
}

#[test]
fn two_objectives_start_two_turns() {
    let mut stage = open("launch");
    let before = titles(&mut stage);
    click(&mut stage, ("objective", 4usize));
    assert_eq!(titles(&mut stage), before, "nothing starts without the launch");
    click(&mut stage, "launch");
    let after = titles(&mut stage);
    assert_eq!(after.len(), before.len() + 2);
    assert!(stage.find("launch").is_none(), "the dialog closes");
    let stage_of = stage.update(|cx| cx.replica().pulls[&PullId::from("pr_7")].review.stage);
    assert_eq!(stage_of, ReviewStage::Running);
}

#[test]
fn the_keyboard_is_enough_to_launch() {
    let mut stage = open("launch");
    let before = titles(&mut stage).len();
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "space");
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "space");
    press(&mut stage, "enter");
    let after = titles(&mut stage);
    assert_eq!(after.len(), before + 1, "the first one was unchecked");
    assert_eq!(after.last().map(String::as_str), Some("Les tests vérifient l’ajout"));
}

#[test]
fn a_sentence_of_the_user_is_an_objective() {
    let mut stage = open("launch-own");
    press(&mut stage, "enter");
    assert_eq!(titles(&mut stage).last().map(String::as_str), Some("Une page vide ne casse pas l’import"));
}

#[test]
fn a_kept_sentence_is_checked_and_an_own_one_can_go() {
    let mut stage = open("launch-own");
    click(&mut stage, "keep");
    stage.wait(LOAD);
    let first = stage.find(("objective", 0usize)).expect("the new objective is first");
    assert!(first.label().is_some_and(|label| label.starts_with("Une page vide")));
    assert_eq!(first.checked(), Some(true));

    press(&mut stage, "down");
    press(&mut stage, "delete");
    click(&mut stage, "forget-yes");
    stage.wait(LOAD);
    let first = stage.find(("objective", 0usize)).expect("the others stay");
    assert!(first.label().is_some_and(|label| !label.starts_with("Une page vide")));
}

#[test]
fn escape_answers_the_question_then_closes_the_dialog() {
    let mut stage = open("launch-remove");
    assert!(stage.find("forget-yes").is_some());
    press(&mut stage, "escape");
    assert!(stage.find("forget-yes").is_none());
    assert!(stage.find("launch").is_some());
    press(&mut stage, "escape");
    assert!(stage.find("launch").is_none());
}

#[test]
fn nothing_to_prove_means_nothing_to_launch() {
    let mut stage = open("launch");
    let before = titles(&mut stage);
    click(&mut stage, ("objective", 1usize));
    press(&mut stage, "enter");
    click(&mut stage, "launch");
    assert_eq!(titles(&mut stage), before);
    assert!(stage.find("launch").is_some(), "the dialog waits");
}

#[test]
fn the_launch_takes_the_repositories() {
    let mut stage = open("launch");
    click(&mut stage, ("repo", 0usize));
    click(&mut stage, "launch");
    let pull = PullId::from("pr_7");
    let last = stage.update(|cx| cx.replica().objectives_of(&pull).last().map(|one| (*one).clone())).expect("one");
    assert_eq!(last.repos.len(), 1, "the repository that the user left out is not read");
}

#[test]
fn a_high_limit_is_said_before_the_launch() {
    assert!(open("launch").find("cost").is_none());
    assert!(open("launch-limits").find("cost").is_some());
}

#[test]
fn a_new_pull_request_starts_its_review_without_a_change_of_page() {
    let mut stage = open("review-arrived-choice");
    click(&mut stage, segment("objectives", 4));
    click(&mut stage, "arrived-launch");
    let launched = |stage: &mut Stage| {
        let pull = PullId::from("pr_12");
        stage.update(|cx| cx.replica().objectives_of(&pull).into_iter().cloned().collect::<Vec<_>>())
    };
    let objectives = launched(&mut stage);
    assert_eq!(objectives.len(), 1);
    assert_eq!(objectives[0].title, "Relecture générale");
    assert!(!objectives[0].repos.is_empty(), "Claude can read the other repositories");
    assert!(stage.find("send").is_some(), "the thread stays on the screen");
    assert!(stage.find("arrived-launch").is_none());
    stage.wait(Duration::from_secs(5));
    assert!(stage.find("arrived-objective").is_none(), "the notification goes away");
}

#[test]
fn later_closes_the_notification_and_starts_nothing() {
    let mut stage = open("review-arrived");
    click(&mut stage, "arrived-later");
    assert!(stage.find("arrived-launch").is_none());
    assert!(stage.update(|cx| cx.replica().objectives_of(&PullId::from("pr_12")).is_empty()));
}

#[test]
fn ready_messages_open_their_review() {
    let mut stage = open("review-ready");
    click(&mut stage, "ready-read");
    stage.wait(LOAD);
    assert!(stage.find("send-all").is_some());
    assert!(stage.find("ready-read").is_none());
}

#[test]
fn an_objective_of_the_app_takes_the_words_of_the_user_then_the_original_ones() {
    let mut stage = open("launch");
    let before = label(&mut stage, ("objective", 2usize));
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "f2");
    assert!(stage.find("restore").is_none(), "there is nothing to restore");
    press(&mut stage, "enter");
    press(&mut stage, "f2");
    assert!(stage.find("restore").is_none(), "the same words are not a change");
    stage.press("ctrl-a");
    stage.write("Aucun module ne lit la base");
    press(&mut stage, "enter");
    stage.wait(LOAD);
    assert!(label(&mut stage, ("objective", 2usize)).starts_with("Aucun module ne lit la base"));
    assert!(stage.find("launch").is_some(), "Enter saves the words and starts nothing");

    stage.hover(("objective", 2usize));
    click(&mut stage, ("edit", 2usize));
    click(&mut stage, "restore");
    stage.wait(LOAD);
    assert_eq!(label(&mut stage, ("objective", 2usize)), before);
}

#[test]
fn escape_leaves_the_words_of_an_objective_before_the_dialog() {
    let mut stage = open("launch-edit");
    stage.write("xyz");
    press(&mut stage, "escape");
    assert!(stage.find("edit-save").is_none() && stage.find("launch").is_some());
    assert!(!label(&mut stage, ("objective", 2usize)).contains("xyz"));
    press(&mut stage, "escape");
    assert!(stage.find("launch").is_none());
}

#[test]
fn a_hidden_objective_of_the_app_comes_back() {
    let mut stage = open("launch");
    let before = titles(&mut stage);
    press(&mut stage, "down");
    press(&mut stage, "down");
    press(&mut stage, "delete");
    assert_eq!(hidden(&mut stage), ["truth"]);
    assert!(stage.find(("objective", 4usize)).is_none(), "the list has one objective less");
    click(&mut stage, "launch");
    assert_eq!(titles(&mut stage), before, "the hidden objective was the checked one, so nothing is left to start");

    click(&mut stage, "hidden");
    click(&mut stage, ("show", 0usize));
    assert!(hidden(&mut stage).is_empty());
    assert!(stage.find("hidden").is_none());
    assert_eq!(stage.find(("objective", 1usize)).and_then(|one| one.checked()), Some(true));
}

#[test]
fn the_objective_of_the_settings_comes_first() {
    let mut stage = open("review");
    set(&mut stage, |settings| settings.review.objective = Some("general".into()));
    click(&mut stage, "launch-review");
    assert!(label(&mut stage, ("objective", 0usize)).starts_with("Relecture générale"));
    assert_eq!(stage.find(("objective", 0usize)).and_then(|one| one.checked()), Some(true));
}

#[test]
fn the_user_decides_when_a_limit_is_high() {
    let mut stage = open("launch-limits");
    set(&mut stage, |settings| settings.alerts.limits = 90);
    assert!(stage.find("cost").is_none());
}

#[test]
fn a_text_for_one_review_goes_with_this_review_only() {
    let mut stage = open("launch-text-once");
    assert!(stage.find("sent-drop").is_some(), "the dialog says that the text is not the usual one");
    click(&mut stage, "launch");
    let prompt = last(&mut stage, "pr_7").prompt.expect("a text for this review");
    assert!(prompt.starts_with("Cette PR part ce soir.") && prompt.contains("{{objectives}}"));
    assert_eq!(saved(&mut stage).general, None);
}

#[test]
fn the_usual_text_comes_back_with_one_click() {
    let mut stage = open("launch-text-once");
    click(&mut stage, "sent-drop");
    click(&mut stage, "launch");
    assert_eq!(last(&mut stage, "pr_7").prompt, None);
}

#[test]
fn a_text_for_all_the_reviews_is_saved() {
    let mut stage = open("launch-text-changed");
    click(&mut stage, "sent-always");
    assert!(saved(&mut stage).general.is_some_and(|text| text.starts_with("Cette PR part ce soir.")));
    assert!(stage.find("launch").is_some() && stage.find("sent-drop").is_none());
    click(&mut stage, "launch");
    assert_eq!(last(&mut stage, "pr_7").prompt, None, "the engine uses the saved text");
}

#[test]
fn a_text_without_the_objectives_goes_nowhere() {
    let mut stage = open("launch-text-empty");
    assert!(label(&mut stage, "sent-note").contains("{{objectives}}"));
    press(&mut stage, "ctrl-enter");
    click(&mut stage, "sent-once");
    click(&mut stage, "sent-always");
    assert!(stage.find("text").is_some(), "the editor stays");
    assert_eq!(saved(&mut stage).general, None);
}

#[test]
fn a_text_with_a_problem_has_no_preview() {
    let mut stage = open("launch-text-problem");
    assert!(label(&mut stage, "problem").starts_with("Ligne 1"));
    click(&mut stage, segment("sent-view", 1));
    assert!(stage.find("text").is_some() && stage.find("preview").is_none());
}

#[test]
fn the_preview_shows_the_message_then_gives_the_text_back() {
    let mut stage = open("launch-text-preview");
    assert!(stage.find("preview").is_some() && stage.find("text").is_none());
    click(&mut stage, segment("sent-view", 0));
    stage.write("Nouveau. ");
    press(&mut stage, "ctrl-enter");
    click(&mut stage, "launch");
    assert!(last(&mut stage, "pr_7").prompt.is_some_and(|text| text.contains("Nouveau. ")));
}

#[test]
fn the_text_of_a_repository_stays_in_this_repository() {
    let mut stage = open("launch-text-repo");
    let own = saved(&mut stage).repos["atelier/nodes"].clone();
    stage.click("text");
    stage.press("ctrl-home");
    stage.write("D’abord les noms.\n");
    press(&mut stage, "ctrl-enter");
    press(&mut stage, "enter");
    let prompt = last(&mut stage, "pr_12").prompt.expect("a text for this review");
    assert!(prompt.starts_with("D’abord les noms.") && prompt.contains("une migration sans retour"));
    assert!(prompt.contains("{{objectives}}") && !prompt.contains("{{general}}"), "{prompt}");

    let mut stage = open("launch-text-repo");
    stage.click("text");
    stage.press("ctrl-home");
    stage.write("D’abord les noms.\n");
    click(&mut stage, "sent-always");
    let review = saved(&mut stage);
    assert_eq!(review.repos["atelier/nodes"], format!("D’abord les noms.\n{own}"));
    assert_eq!(review.general, None, "the other repositories keep their text");
}

#[test]
fn the_words_of_the_user_do_not_go_without_a_question() {
    let mut stage = open("launch-text-leave");
    press(&mut stage, "escape");
    assert!(stage.find("sent-leave").is_none() && stage.find("text").is_some(), "Escape answers no");
    press(&mut stage, "escape");
    click(&mut stage, "sent-leave");
    assert!(stage.find("launch").is_some() && stage.find("sent-drop").is_none());

    click(&mut stage, "sent");
    press(&mut stage, "escape");
    assert!(stage.find("launch").is_some(), "nothing changed, so there is no question");
}
