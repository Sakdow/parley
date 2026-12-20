//! What the app needs on the computer: the engine looks, and it writes the name for the commits.

use crate::app::{App, Window};
use fake_claude::Scenario;
use protocol::*;
use std::fs;

fn state(window: &Window, need: &Need) -> Option<SetupState> {
    window.replica.setup.iter().find(|item| item.need == *need).map(|item| item.state.clone())
}

#[test]
fn the_engine_tells_what_is_ready_and_what_is_missing() {
    let app = App::new(Scenario::new());
    let repo = app.repo("api", &[("go.mod", "module api\n")]);
    let mut window = app.window();
    window.workspace("Work", &[&repo]);
    window.command(Command::CheckSetup).unwrap();
    let go = |window: &Window| {
        let item = window
            .replica
            .setup
            .iter()
            .find(|item| matches!(&item.need, Need::Language { language, .. } if language == "Go"));
        item.map(|item| item.state.clone())
    };
    let language = window.until("the language of the repository", go);
    assert!(matches!(language, SetupState::Ready { .. } | SetupState::Installable { .. }), "{language:?}");
    assert!(matches!(state(&window, &Need::Claude), Some(SetupState::Ready { .. })));
    assert!(matches!(state(&window, &Need::Git), Some(SetupState::Ready { .. })));
    assert_eq!(state(&window, &Need::Workspace), Some(SetupState::Ready { found: "1".into() }));
    assert_eq!(state(&window, &Need::Identity), Some(SetupState::Ready { found: "Dev <dev@localhost>".into() }));
    assert_eq!(state(&window, &Need::Forge), Some(SetupState::Missing));
}

#[test]
fn the_name_for_the_commits_goes_to_the_git_of_the_user() {
    let app = App::new(Scenario::new());
    let repo = app.repo("api", &[("README.md", "# API\n")]);
    fs::write(app.path("home/.gitconfig"), "[init]\n\tdefaultBranch = main\n").unwrap();
    let mut window = app.window();
    window.workspace("Work", &[&repo]);
    window.command(Command::CheckSetup).unwrap();
    window.until("no name for the commits", |window| {
        (state(window, &Need::Identity)? == SetupState::Missing).then_some(())
    });

    let wrong = window.command(Command::SetIdentity { name: "Ada".into(), email: "ada at forge".into() });
    assert_eq!(wrong.unwrap_err().code, RefusalCode::Invalid);
    window.command(Command::SetIdentity { name: " Ada Lovelace ".into(), email: "ada@forge.test".into() }).unwrap();
    let ready = SetupState::Ready { found: "Ada Lovelace <ada@forge.test>".into() };
    window.until("the name for the commits", |window| (state(window, &Need::Identity)? == ready).then_some(()));
    let config = fs::read_to_string(app.path("home/.gitconfig")).unwrap();
    assert!(config.contains("Ada Lovelace") && config.contains("ada@forge.test"), "{config}");
}

#[test]
fn a_build_for_development_refuses_to_look_for_an_update() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    let refused = window.command(Command::CheckUpdate).unwrap_err();
    assert_eq!(refused.code, RefusalCode::Invalid, "{}", refused.detail);
}
