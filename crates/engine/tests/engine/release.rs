//! The last published release opens the data of this build. The app of the releases and the app of development share
//! it.

use crate::app::{App, until};
use fake_claude::Scenario;
use protocol::{wire::ToEngine, *};
use std::{
    fs,
    process::{Child, Stdio},
};

/// The engine program of the last published release. The CI downloads it. Without it, the test has nothing to try.
const RELEASE_VARIABLE: &str = "APP_RELEASE_ENGINE";

/// A process of the test that does not stay after a failure.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_last_release_opens_the_data_of_this_build() {
    let Some(release) = std::env::var_os(RELEASE_VARIABLE) else {
        println!("{RELEASE_VARIABLE} names no program, so no release opens the data");
        return;
    };
    let mut app = App::new(Scenario::new());
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Hello");
    assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
    let settings = Settings { contrast: 1.2, ..window.replica.settings.clone() };
    window.command(Command::UpdateSettings(settings.into())).unwrap();
    let file = app.state().join("config/settings.json");
    until("the settings file", || fs::read_to_string(&file).ok().filter(|text| text.contains("1.2")));
    window.tell(ToEngine::Shutdown { when_idle: false, by: None });
    assert!(app.ends(), "this build stops");

    let log = fs::File::options().append(true).open(app.path("engine.log")).unwrap();
    let mut older = app.program(&release);
    let mut older = Running(older.stdin(Stdio::null()).stdout(Stdio::null()).stderr(log).spawn().unwrap());
    // The engine answers once it has read the database and the settings.
    until("the release answers", || {
        if let Some(status) = older.0.try_wait().unwrap() {
            panic!("the release ended with {status} and did not open the data of this build");
        }
        app.program(&release).args(["stop", "--now"]).output().unwrap().status.success().then_some(())
    });
    let status = until("the release stops", || older.0.try_wait().unwrap());
    assert!(status.success(), "the release ended with {status}");

    app.start();
    let mut window = app.window();
    window.show(&thread);
    assert!(window.turn(&thread, &turn).is_some(), "this build reads the data after the release");
    assert_eq!(window.replica.settings.contrast, 1.2);
}
