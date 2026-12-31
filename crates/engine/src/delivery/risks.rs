//! What the user must know before a delivery leaves: no test after the last change, a secret in a new line, a conflict
//! with the base.

use super::Work;
use protocol::*;
use std::collections::HashSet;

const REFERENCES: &str = "refs/app-plans";
const MAX_SECRETS: usize = 5;
/// Names of programs and of scripts that run tests.
const TESTS: [&str; 12] =
    ["test", "tests", "vitest", "jest", "pytest", "mocha", "phpunit", "rspec", "ctest", "nextest", "playwright", "tox"];
/// Files where a value has no quotes.
const PLAIN_VALUES: [&str; 7] = ["env", "yaml", "yml", "toml", "ini", "properties", "conf"];

/// When the tests ran for the last time, by Claude or by the user in the app.
pub fn last_test(steps: &[Step]) -> Option<Timestamp> {
    let test = |step: &&Step| match &step.body {
        StepBody::Tool(tool) => {
            tool.verb == ToolVerb::Run
                && tool.state != ToolState::Refused
                && runs_tests(tool.input["command"].as_str().unwrap_or(&tool.target))
        }
        _ => false,
    };
    steps.iter().filter(test).map(|step| step.at).max()
}

fn runs_tests(command: &str) -> bool {
    command.split(['&', '|', ';', '\n']).any(|part| {
        let mut words = part.split_whitespace().skip_while(|word| word.contains('=')).enumerate();
        words.any(|(place, word)| {
            let name = word.rsplit('/').next().unwrap_or(word).split(':').next().unwrap_or(word);
            // `test -f file` is a word of the shell.
            TESTS.contains(&name) && !(place == 0 && name == "test")
        })
    })
}

/// When Claude wrote for the last time a source file of this repository.
fn last_change(repo: &RepoId, turns: &[Turn], steps: &[Step]) -> Option<Timestamp> {
    let source = |file: &&FileStat| file.repo.base() == *repo && file_part(&file.path) != FilePart::Other;
    let turn = turns.iter().rev().find(|turn| turn.changed.iter().any(|file| source(&file)))?;
    let writes = steps.iter().filter(|step| step.turn == turn.id).filter(
        |step| matches!(&step.body, StepBody::Tool(tool) if matches!(tool.verb, ToolVerb::Edit | ToolVerb::Write)),
    );
    writes.map(|step| step.at).max().or(Some(turn.started_at))
}

pub fn not_tested(repo: &RepoId, page: &ThreadPage, ran: Option<Timestamp>) -> Option<DeliveryRisk> {
    let changed = last_change(repo, &page.turns, &page.steps)?;
    let tested = last_test(&page.steps).max(ran).is_some_and(|at| at >= changed);
    (!tested).then(|| DeliveryRisk::NotTested { repo: repo.clone() })
}

/// The lines that the delivery adds and that look like a secret.
pub fn secrets(repo: &RepoId, files: &[FileDiff], chosen: &HashSet<&str>) -> Vec<DeliveryRisk> {
    files
        .iter()
        .filter(|file| chosen.contains(file.path.as_str()))
        .flat_map(|file| {
            let plain = file.path.rsplit(['.', '/']).next().is_some_and(|end| PLAIN_VALUES.contains(&end));
            let added = file.hunks.iter().flat_map(|hunk| &hunk.lines).filter(|line| line.kind() == LineKind::Added);
            added.filter_map(move |line| {
                let (number, what) = (line.new?, secret(&line.text, plain)?);
                let (path, what) = (file.path.clone(), what.to_string());
                Some(DeliveryRisk::Secret { repo: repo.clone(), path, line: number, what })
            })
        })
        .take(MAX_SECRETS)
        .collect()
}

/// The kind of the secret that a line has. `plain` if the file writes its values without quotes.
fn secret(line: &str, plain: bool) -> Option<&'static str> {
    if line.contains("PRIVATE KEY-----") && line.contains("-----BEGIN") {
        return Some("private_key");
    }
    let (masked, _) = secrets::mask(line);
    if masked.contains("[token]") && !line.contains("[token]") {
        return Some("token");
    }
    let (start, end) = masked.split_once("[secret]")?;
    let value = line.strip_prefix(start)?.strip_suffix(end).unwrap_or_default();
    let literal = plain || start.ends_with(['"', '\'', '`']) || start.ends_with(':');
    let written = value.len() >= 8 && !value.contains(['$', '{', '<', '(', ' ']) && !is_example(value);
    (literal && written).then_some("password")
}

fn is_example(value: &str) -> bool {
    let value = value.to_lowercase();
    ["example", "change", "password", "secret", "xxx", "***", "your", "placeholder", "dummy", "process.env"]
        .iter()
        .any(|word| value.contains(word))
}

/// The files that the base changed on the same lines. The commits and the changes on the disk count.
pub fn conflict(git: &git::Repo, work: &Work, base: &str) -> Option<DeliveryRisk> {
    let remote = format!("refs/remotes/origin/{base}");
    if !git.has_commit(&remote).unwrap_or(false) {
        return None;
    }
    let plans = git.checkpoints(REFERENCES);
    let found = plans.save("now").and_then(|now| git.conflicts(&remote, &now.commit));
    if let Err(error) = plans.prune(&HashSet::new()) {
        tracing::info!(%error, "the snapshot of a plan stays");
    }
    match found {
        Ok(paths) if paths.is_empty() => None,
        Ok(paths) => Some(DeliveryRisk::Conflict { repo: work.repo.id.clone(), paths }),
        Err(error) => {
            tracing::info!(%error, "the conflicts with the base are not known");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;
    use serde_json::json;

    #[test]
    fn a_command_runs_tests() {
        for command in [
            "npm test",
            "cd api && npm run test:unit -- --run",
            "CI=1 npx vitest run",
            "cargo nextest run",
            "go test ./...",
            "./node_modules/.bin/jest src",
            "python -m pytest -q",
        ] {
            assert!(runs_tests(command), "{command}");
        }
        for command in ["test -f a", "ls tests.md", "git status", "cat src/test.ts", "echo latest"] {
            assert!(!runs_tests(command), "{command}");
        }
    }

    fn step(turn: &Turn, at: i64, verb: ToolVerb, command: &str) -> Step {
        let tool = ToolStep {
            call: at.to_string(),
            name: "x".into(),
            verb,
            target: command.into(),
            input: json!({ "command": command }),
            output: None,
            state: ToolState::Done,
            ended_at: None,
            parent: None,
            cause: None,
            background: false,
            stopped: false,
            resumes: None,
        };
        Step {
            id: StepId::from(at.to_string().as_str()),
            thread: turn.thread.clone(),
            turn: turn.id.clone(),
            index: at as u32,
            at: Timestamp(at),
            body: StepBody::Tool(tool),
        }
    }

    #[test]
    fn a_test_before_the_last_change_does_not_count() {
        let thread = fixtures::thread("a");
        let repo = RepoId::from("r");
        let file =
            |path: &str| FileStat { repo: repo.clone(), path: path.into(), old_path: None, added: 1, removed: 0 };
        let turn = Turn { changed: vec![file("src/a.ts")], ..fixtures::turn("t", &thread, 0) };
        let page = |steps: Vec<Step>, turn: &Turn| ThreadPage {
            turns: vec![turn.clone()],
            steps,
            ..fixtures::page(thread.clone())
        };
        let (test, edit) = (step(&turn, 10, ToolVerb::Run, "npm test"), step(&turn, 20, ToolVerb::Edit, "src/a.ts"));
        let risk = Some(DeliveryRisk::NotTested { repo: repo.clone() });
        assert_eq!(not_tested(&repo, &page(vec![test, edit.clone()], &turn), None), risk);
        let later = step(&turn, 30, ToolVerb::Run, "npm test");
        assert_eq!(not_tested(&repo, &page(vec![edit.clone(), later], &turn), None), None);
        assert_eq!(not_tested(&repo, &page(vec![edit], &turn), Some(Timestamp(40))), None, "the user ran it");
        let text = Turn { changed: vec![file("README.md")], ..turn.clone() };
        assert_eq!(not_tested(&repo, &page(Vec::new(), &text), None), None, "a text has no test");
    }

    #[test]
    fn a_secret_is_a_value_and_not_a_name() {
        let random = "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY";
        for (line, plain, kind) in [
            (format!("const password = \"{}\";", &random[..14]), false, Some("password")),
            (format!("DB_PASSWORD={}", &random[..14]), true, Some("password")),
            (format!("const key = 'ghp_{random}';"), false, Some("token")),
            (format!("-----BEGIN RSA {}-----", "PRIVATE KEY"), false, Some("private_key")),
            ("const password = process.env.DB_PASSWORD;".into(), false, None),
            ("password: string;".into(), false, None),
            ("const password = readPassword(input);".into(), false, None),
            ("password: \"changeme-please\"".into(), true, None),
            ("DB_PASSWORD=${DB_PASSWORD}".into(), true, None),
            ("send mail to ada@shop.test".into(), false, None),
        ] {
            assert_eq!(secret(&line, plain), kind, "{line}");
        }
    }
}
