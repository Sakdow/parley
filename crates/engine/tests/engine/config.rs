//! What the user changes: the texts that the app writes, `settings.json` and the files of a repository.

use crate::{
    app::{App, Window, until},
    remote::{Remote, SLUG},
};
use fake_claude::Scenario;
use protocol::*;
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

    /// The texts that Claude received, from the oldest.
    fn asked(&self) -> Vec<String> {
        let text = |message: Value| {
            let content = &message.get("message")?["content"];
            Some(content.as_str().map_or_else(|| content[0]["text"].to_string(), String::from))
        };
        self.claude.received().into_iter().filter_map(text).collect()
    }
}

fn save(window: &mut Window, key: &str, repo: Option<&str>, text: &str) -> Result<(), Refusal> {
    window.command(Command::SavePrompt { key: key.into(), repo: repo.map(String::from), text: text.into() })
}

fn prompt(window: &mut Window, key: &str) -> PromptInfo {
    let Reply::Prompts(all) = window.ask(Query::Prompts).unwrap() else { panic!("no texts") };
    all.into_iter().find(|prompt| prompt.key == key).unwrap_or_else(|| panic!("no text {key}"))
}

fn launch(pull: &PullId, workspace: &WorkspaceId, prompt: Option<&str>) -> ReviewLaunch {
    ReviewLaunch {
        pull: pull.clone(),
        workspace: workspace.clone(),
        objectives: vec![ObjectiveDraft { title: "The value is right".into(), detail: String::new() }],
        repos: Vec::new(),
        prompt: prompt.map(String::from),
    }
}

#[test]
fn the_text_of_a_review_is_the_one_of_the_user() {
    let app = App::new(Scenario::new());
    let remote = Remote::new(&app, &[BEFORE]);
    let mut window = app.window();
    let workspace = window.workspace("Work", &[&remote.clone]);
    remote.connect(&mut window, 1);
    for number in [7, 8] {
        remote.pull(&app, number, "feat: change the value", &[AFTER]);
    }
    remote.poll(&mut window);
    let pull = |window: &mut Window, number: u32| {
        window.until("the pull request", |window| {
            window.replica.pulls.values().find(|pull| pull.number == number).map(|pull| pull.id.clone())
        })
    };
    let (first, second) = (pull(&mut window, 7), pull(&mut window, 8));

    let wrong = save(&mut window, "review", None, "Check {{objectives}}\nin {{pul}}").unwrap_err();
    assert_eq!(wrong.code, RefusalCode::Invalid);
    assert!(wrong.detail.contains("line 2") && wrong.detail.contains("pul"), "{}", wrong.detail);
    save(&mut window, "review", None, "HOUSE RULE\n{{objectives}}\n{{pull_request}}").unwrap();
    save(&mut window, "review", Some(SLUG), "{{general}}\nONLY IN THIS REPOSITORY").unwrap();
    let saved = prompt(&mut window, "review");
    assert_eq!(saved.repos.keys().collect::<Vec<_>>(), [SLUG]);
    assert!(saved.general.unwrap().starts_with("HOUSE RULE"));
    assert!(window.live.iter().any(|live| matches!(live, Live::PromptsChanged)));

    let seen = window.ask(Query::ReviewPrompt(launch(&first, &workspace, None))).unwrap();
    let Reply::Text(seen) = seen else { panic!("{seen:?}") };
    assert!(seen.starts_with("HOUSE RULE") && seen.ends_with("ONLY IN THIS REPOSITORY"), "{seen}");

    window.command(Command::LaunchReview(launch(&first, &workspace, None))).unwrap();
    let asked = until("the review", || app.asked().into_iter().find(|text| text.contains("The value is right")));
    for part in ["HOUSE RULE", "feat: change the value", "ONLY IN THIS REPOSITORY"] {
        assert!(asked.contains(part), "{part}\n{asked}");
    }

    let once = "ONLY THIS TIME\n{{objectives}}";
    window.command(Command::LaunchReview(launch(&second, &workspace, Some(once)))).unwrap();
    let asked = until("the other review", || app.asked().into_iter().find(|text| text.contains("ONLY THIS TIME")));
    assert!(asked.contains("The value is right") && !asked.contains("HOUSE RULE"), "{asked}");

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

#[test]
fn an_objective_of_the_app_can_have_the_words_of_the_user() {
    let app = App::new(Scenario::new());
    let mut window = app.window();
    let templates = |window: &mut Window| {
        let Reply::Templates(all) = window.ask(Query::Templates { slug: SLUG.into() }).unwrap() else { panic!() };
        all
    };
    let before = templates(&mut window);
    let first = before.iter().find(|template| template.builtin).unwrap().clone();
    let change = Command::SaveObjective { key: Some(first.key.clone()), title: "My words".into(), detail: "d".into() };
    window.command(change).unwrap();
    let after = templates(&mut window);
    assert_eq!(after.len(), before.len(), "the change does not add an objective");
    let changed = after.iter().find(|template| template.key == first.key).unwrap();
    assert_eq!((changed.title.as_str(), changed.builtin, changed.changed), ("My words", true, true));
    window.command(Command::ForgetObjective { key: first.key.clone() }).unwrap();
    let back = templates(&mut window).into_iter().find(|template| template.key == first.key).unwrap();
    assert_eq!(back, first);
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
    assert!(window.command(remove("../repos")).is_err());
    assert!(window.command(remove("")).is_err(), "the repository itself stays");
}
