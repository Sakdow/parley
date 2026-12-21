//! The message and the line of Settings, About after a new version that did not start.

use crate::common::*;

#[test]
fn an_update_that_did_not_start_says_it_until_the_user_closes_it() {
    let mut stage = open("update-undone");
    assert!(stage.find("undone-view").is_some(), "the window that opens again says it");
    stage.click("undone-close");
    stage.wait(ANSWER);
    assert!(stage.find("undone-view").is_none(), "close ends the message");
}

#[test]
fn view_opens_about_where_try_again_looks_for_the_version_again() {
    let mut stage = open("update-undone");
    stage.click("undone-view");
    stage.wait(ANSWER);
    assert!(stage.find("undone-view").is_none(), "the message goes once it is read");
    assert!(stage.find("update-skipped").is_some(), "About names the version that did not start");
    stage.click("update-again");
    stage.wait(ANSWER);
    assert!(stage.find("update-skipped").is_none(), "the updates take the version again");
    assert!(stage.find("update-latest").is_some(), "the engine looked at once");
}
