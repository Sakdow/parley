//! What the user changes: the texts that the app writes, `settings.json` and the files of a repository.

use crate::{
    app::{App, Window, until},
    remote::{Remote, SLUG},
};
use fake_claude::Scenario;
use protocol::{wire::ToEngine, *};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::PathBuf};

const BEFORE: (&str, &str) = ("a.ts", "export const a = 1;\n");
const AFTER: (&str, &str) = ("a.ts", "export const a = 2;\n");

impl App {
    fn settings_file(&self) -> PathBuf {
        self.state().join("config/settings.json")
    }

    fn file(&self) -> Value {
        serde_json::from_str(&fs::read_to_string(self.settings_file()).unwrap()).unwrap()
    }
}

fn save(window: &mut Window, key: &str, repo: Option<&str>, text: &str) -> Result<(), Refusal> {
    window.command(Command::SavePrompt { key: key.into(), repo: repo.map(String::from), text: text.into() })
}

fn prompt(window: &mut Window, key: &str) -> PromptInfo {
    let Reply::Prompts(all) = window.ask(Query::Prompts).unwrap() else { panic!("no texts") };
    all.into_iter().find(|prompt| prompt.key == key).unwrap_or_else(|| panic!("no text {key}"))
}

fn launch(pull: &PullId, workspace: &WorkspaceId) -> ReviewLaunch {
    ReviewLaunch {
        pull: pull.clone(),
        workspace: workspace.clone(),
        intent: "The value is right".into(),
        focus: String::new(),
        repos: Vec::new(),
        fresh: false,
    }
}

#[test]
fn the_text_of_a_review_is_the_one_of_the_user() {
    let app = App::new(Scenario::new());
    let remote = Remote::new(&app, &[BEFORE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    remote.pull(&app, 7, "feat: change the value", &[AFTER]);
    remote.poll(&mut window);
    let pull = window.until("the pull request", |window| window.replica.pulls.values().next().map(|p| p.id.clone()));

    let wrong = save(&mut window, "review", None, "Check {{files}}\nin {{pul}}").unwrap_err();
    assert_eq!(wrong.code, RefusalCode::Invalid);
    assert!(wrong.detail.contains("line 2") && wrong.detail.contains("pul"), "{}", wrong.detail);
    save(&mut window, "review", None, "HOUSE RULE {{intent}}\n{{files}}\n{{pull_request}}").unwrap();
    save(&mut window, "review", Some(SLUG), "{{general}}\nONLY IN THIS REPOSITORY").unwrap();
    let saved = prompt(&mut window, "review");
    assert_eq!(saved.repos.keys().collect::<Vec<_>>(), [SLUG]);
    assert!(saved.general.unwrap().starts_with("HOUSE RULE"));
    assert!(window.live.iter().any(|live| matches!(live, Live::PromptsChanged)));

    window.command(Command::LaunchReview(launch(&pull, &workspace))).unwrap();
    let asked = until("the review", || app.asked().into_iter().find(|text| text.contains("HOUSE RULE")));
    for part in ["HOUSE RULE The value is right", "feat: change the value", "ONLY IN THIS REPOSITORY"] {
        assert!(asked.contains(part), "{part}\n{asked}");
    }

    window.command(Command::ResetPrompt { key: "review".into(), repo: None }).unwrap();
    assert_eq!(prompt(&mut window, "review").general, None);
}

#[test]
fn claude_reads_the_descriptions_of_the_user() {
    let app = App::new(Scenario::new());
    let folder = app.repo("nodes", &[BEFORE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&folder]);
    let key = "tool.report_turn";
    let original = prompt(&mut window, key).original;
    save(&mut window, key, None, "Call it at the end.").unwrap();
    assert_eq!(prompt(&mut window, key).general.as_deref(), Some("Call it at the end."));
    assert!(save(&mut window, "tool.nothing", None, "x").is_err(), "the app has no such tool");
    save(&mut window, "system", None, "Answer in Latin. Settings: {{config}}").unwrap();

    let repo = Subject::Repo { repo: window.repo("nodes") };
    let thread = window.thread(&workspace, vec![repo]);
    let turn = window.send(&thread, "Hello");
    assert_eq!(window.end(&thread, &turn).state, TurnState::Done);
    let flags = app.claude.starts().concat().join(" ");
    let tools = app.claude.tools();
    let tool = tools.iter().find(|tool| tool["name"] == "report_turn").unwrap();
    assert_eq!(tool["description"], "Call it at the end.");
    assert!(flags.contains("Answer in Latin.") && flags.contains("config"), "{flags}");

    save(&mut window, key, None, &original).unwrap();
    assert_eq!(prompt(&mut window, key).general, None, "the same text as the original is not a change");
}

#[test]
fn the_first_skill_starts_the_message_as_a_command_of_the_user() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let (turn, skill) = (TurnId::new(), |name: &str| Attachment::Skill { name: name.into() });
    let attachments = vec![skill("doctor"), skill("review")];
    let outgoing = Outgoing {
        thread: thread.clone(),
        turn: turn.clone(),
        text: "Check it".into(),
        attachments,
        when: SendWhen::Now,
    };
    window.command(Command::Send(outgoing)).unwrap();
    window.end(&thread, &turn);
    let asked = app.asked();
    let text = asked.last().unwrap();
    assert!(text.starts_with("/doctor Use these skills: `review`."), "{text}");
    assert!(text.contains("Check it"), "{text}");
}

#[test]
fn the_file_and_the_settings_stay_equal() {
    let app = App::with_settings(Scenario::new(), None);
    let mut window = app.window();
    let path = until("the first file", || app.settings_file().exists().then(|| app.settings_file()));
    assert_eq!(app.file(), json!({}), "the file has only the changes");
    assert!(app.state().join("config/README.md").exists());

    fs::write(&path, r#"{ "contrast": 1.2, "review": { "shrot": true, "hold_secs": 600 } }"#).unwrap();
    window.until("the settings of the file", |window| (window.replica.settings.contrast == 1.2).then_some(()));
    assert_eq!(window.replica.settings.review.hold_secs, 60, "a number out of range goes to the nearest one");
    let problem = window.until("the wrong line", |window| window.replica.settings_file.problem.clone());
    let SettingsProblem::Ignored { settings } = problem else { panic!("{problem:?}") };
    assert_eq!(settings[0].0, "review.shrot");

    let settings = Settings { theme: ThemeChoice::Light, ..window.replica.settings.clone() };
    window.command(Command::UpdateSettings(settings.into())).unwrap();
    let file = until("the change in the file", || Some(app.file()).filter(|file| file["theme"] == "light"));
    assert_eq!(file["review"]["shrot"], true, "the app keeps a line that it does not know");

    fs::write(&path, "{ \"theme\": ").unwrap();
    window.until("the broken file", |window| match &window.replica.settings_file.problem {
        Some(SettingsProblem::NotReadable { .. }) => Some(()),
        _ => None,
    });
    let settings = Settings { contrast: 0.9, ..window.replica.settings.clone() };
    window.command(Command::UpdateSettings(settings.into())).unwrap();
    assert_eq!(window.replica.settings.theme, ThemeChoice::Light, "a broken file changes nothing");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(fs::read_to_string(&path).unwrap(), "{ \"theme\": ", "the app does not lose what the user writes");

    fs::write(&path, r#"{ "theme": "dark" }"#).unwrap();
    window.until("the corrected file", |window| {
        let is_dark = window.replica.settings.theme == ThemeChoice::Dark;
        (is_dark && window.replica.settings_file.problem.is_none()).then_some(())
    });
}

#[test]
fn a_choice_made_while_the_file_is_broken_goes_in_it_once_it_is_correct() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    until("the first file", || app.settings_file().exists().then_some(()));
    fs::write(app.settings_file(), "{ \"trace\": true, ").unwrap();
    window.until("the error", |window| window.replica.settings_file.problem.clone());
    let wanted = Settings { theme: ThemeChoice::Light, ..window.replica.settings.clone() };
    window.command(Command::UpdateSettings(wanted.into())).unwrap();
    fs::write(app.settings_file(), "{ \"trace\": true }").unwrap();
    window.until("the corrected file", |window| window.replica.settings.trace.then_some(()));
    assert_eq!(window.replica.settings.theme, ThemeChoice::Light);
    until("both changes in the file", || {
        Some(app.file()).filter(|file| file["theme"] == "light" && file["trace"] == true)
    });
}

#[test]
fn a_choice_just_before_the_end_stays() {
    let mut app = App::new(Scenario::new());
    for (theme, is_kill) in [(ThemeChoice::Light, true), (ThemeChoice::System, false)] {
        let mut window = app.window();
        let wanted = Settings { theme, ..window.replica.settings.clone() };
        window.command(Command::UpdateSettings(wanted.into())).unwrap();
        if is_kill {
            app.kill();
        } else {
            window.tell(ToEngine::Shutdown { when_idle: false, by: None });
            assert!(app.ends());
        }
        app.start();
        assert_eq!(app.window().replica.settings.theme, theme);
    }
}

#[test]
fn a_change_of_the_file_without_the_app_applies_at_the_next_start() {
    let mut app = App::new(Scenario::new());
    app.kill();
    fs::create_dir_all(app.state().join("config")).unwrap();
    fs::write(
        app.settings_file(),
        r#"{ "claude": { "args": ["--effort", "low"], "env": { "A_NAME": "b" }, "limits_mins": 0 } }"#,
    )
    .unwrap();
    app.start();
    let folder = app.repo("nodes", &[BEFORE]);
    let mut window = app.window();
    assert_eq!(window.replica.settings.claude.args, ["--effort", "low"], "the first window already sees the file");
    assert_eq!(window.replica.settings.claude.env, BTreeMap::from([("A_NAME".into(), "b".into())]));
    let workspace = window.workspace("Work", &[&folder]);
    let repo = Subject::Repo { repo: window.repo("nodes") };
    let thread = window.thread(&workspace, vec![repo]);
    let turn = window.send(&thread, "Hello");
    window.end(&thread, &turn);
    let starts = app.claude.starts();
    assert!(starts.last().unwrap().windows(2).any(|pair| pair == ["--effort", "low"]), "{starts:?}");
}

/// The settings file of an app without tickets and steps, with a setting that only that app knows.
#[test]
fn an_update_keeps_the_forge_its_token_and_the_choices_of_the_user() {
    let mut app = App::new(Scenario::new());
    let remote = Remote::new(&app, &[BEFORE]);
    let mut window = app.window();
    window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    let url = window.replica.settings.forge.url.clone().unwrap();
    until("the settings file", || app.settings_file().exists().then_some(()));
    window.tell(ToEngine::Shutdown { when_idle: false, by: None });
    assert!(app.ends());

    let file = json!({ "forge": { "url": url }, "claude": { "model": "opus", "effort": "xhigh", "limits_mins": 0 },
                       "review": { "hold_secs": 0, "apart": true }, "detail": "detailed" });
    fs::write(app.settings_file(), file.to_string()).unwrap();
    remote.pull(&app, 7, "feat: change the value", &[AFTER]);

    app.start();
    let mut window = app.window();
    let settings = window.replica.settings.clone();
    assert_eq!((settings.forge.url.as_ref(), settings.forge.has_token), (Some(&url), true));
    assert_eq!((settings.claude.model.as_deref(), settings.claude.effort), (Some("opus"), Some(Effort::Xhigh)));
    assert_eq!((settings.review.hold_secs, settings.detail), (0, Detail::Detailed));
    assert_eq!((settings.tracker, settings.crew), (TrackerSettings::default(), CrewSettings::default()));
    assert_eq!(app.file()["review"]["apart"], true, "a setting that this app does not know stays in the file");
    window.until("a pull request, read with the token of before", |window| {
        window.replica.pulls.values().next().map(drop)
    });
}

#[test]
fn the_models_of_a_new_claude_code_reach_the_windows_before_a_thread_and_stay_for_the_next_engine() {
    let mut app = App::new(Scenario::new());
    let names = |window: &Window| window.replica.claude.models.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert!(names(&app.window()).is_empty(), "the test says that the fake offers nothing");
    app.kill();
    fs::remove_file(app.state().join("models.json")).unwrap();
    app.start();
    let mut window = app.window();
    window.until("the models", |window| (!window.replica.claude.models.is_empty()).then_some(()));
    assert_eq!(names(&window), ["Big 2", "Small 2", "Small 1"], "the default of Claude Code stays out");
    assert_eq!(app.claude.starts().len(), 1);
    app.kill();
    app.start();
    assert_eq!(names(&app.window()), ["Big 2", "Small 2", "Small 1"], "the next engine offers them at once");
    assert_eq!(app.claude.starts().len(), 1, "the same Claude Code is not asked again");
}

#[test]
fn the_explorer_makes_moves_and_removes() {
    let app = App::new(Scenario::new());
    let folder = app.repo("nodes", &[BEFORE, ("src/b.ts", "b\n")]);
    let mut window = app.window();
    window.workspace("Work", &[&folder]);
    let repo = window.repo("nodes");
    window.command(Command::CreateFolder { repo: repo.clone(), path: "src/new/deep".into() }).unwrap();
    assert!(folder.join("src/new/deep").is_dir());

    let rename = |from: &str, to: &str| Command::MoveEntry { repo: repo.clone(), from: from.into(), to: to.into() };
    window.command(rename("a.ts", "src/new/a.ts")).unwrap();
    assert_eq!(fs::read_to_string(folder.join("src/new/a.ts")).unwrap(), BEFORE.1);
    for (from, to, code) in [
        ("src/b.ts", "src/new/a.ts", RefusalCode::WrongState),
        ("src", "src/new/src", RefusalCode::Invalid),
        ("nothing", "other", RefusalCode::NotFound),
        ("src/b.ts", "../b.ts", RefusalCode::Invalid),
    ] {
        assert_eq!(window.command(rename(from, to)).unwrap_err().code, code, "{from} to {to}");
    }
    assert!(folder.join("src/b.ts").exists());

    let remove = |path: &str| Command::RemoveEntry { repo: repo.clone(), path: path.into() };
    window.command(remove("src/new")).unwrap();
    assert!(!folder.join("src/new").exists());
    let kept = app.path("home/.local/share/Trash/files/new/a.ts");
    assert_eq!(fs::read_to_string(kept).unwrap(), BEFORE.1, "the trash of the system keeps the files");

    let restore = |path: &str| Command::RestoreEntry { repo: repo.clone(), path: path.into() };
    window.command(restore("src/new")).unwrap();
    assert_eq!(fs::read_to_string(folder.join("src/new/a.ts")).unwrap(), BEFORE.1);
    assert_eq!(window.command(restore("src/new")).unwrap_err().code, RefusalCode::WrongState, "it is back already");
    window.command(remove("src/b.ts")).unwrap();
    fs::write(folder.join("src/b.ts"), "another").unwrap();
    assert_eq!(window.command(restore("src/b.ts")).unwrap_err().code, RefusalCode::WrongState);
    assert_eq!(fs::read_to_string(folder.join("src/b.ts")).unwrap(), "another", "a new file stays");
    assert_eq!(window.command(restore("never.ts")).unwrap_err().code, RefusalCode::NotFound);

    assert!(window.command(remove("../repos")).is_err());
    assert!(window.command(remove("")).is_err(), "the repository itself stays");
}
