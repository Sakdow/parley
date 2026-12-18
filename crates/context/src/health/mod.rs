//! Lines of a rule that are no longer true, found without AI. A doubt gives no alert, because a false alert costs more
//! than a missed one.

mod claims;
mod commands;
mod paths;

use crate::{
    Globs, markdown,
    place::folder_of,
    sources::{self, Source, Zone},
    tree::Tree,
};
use commands::Commands;
use paths::Paths;
use protocol::{Finding, Repo, StaleLine, Timestamp};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

const UNUSED_AFTER: Duration = Duration::from_secs(30 * 24 * 3600);
/// A repository that nobody uses loads no rule, and this says nothing about its rules.
const MIN_SESSIONS: u32 = 10;
const MAX_TEXT: usize = 300;

/// The loads that the engine counted for one repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// The path of a rule, relative to the repository, and its last load.
    pub loads: BTreeMap<String, Timestamp>,
    /// When the engine started to count.
    pub since: Timestamp,
    /// The sessions in this repository during the last 30 days.
    pub sessions: u32,
    pub now: Timestamp,
}

/// Reads the rules of the repository and compares them with its files.
#[tracing::instrument(skip_all)]
pub fn check(home: &Path, repo: &Repo, history: &History) -> Vec<StaleLine> {
    let tree = Tree::read(&repo.path, "");
    let paths = Paths::new(&repo.path, &tree);
    let commands = Commands::read(&repo.path, &tree);
    let mut out: Vec<StaleLine> = Vec::new();
    for source in sources::of_repo(home, &repo.path, &tree) {
        let Some(path) = source.in_repo(&repo.path) else { continue };
        let base = match &source.zone {
            Zone::Folder(folder) => folder.as_str(),
            _ => "",
        };
        let mut add = |line: usize, text: &str, finding: Finding| {
            let proposal = match &finding {
                Finding::MissingFile { name } => moved(&tree, base, text, name),
                _ => None,
            };
            let text = text.trim().chars().take(MAX_TEXT).collect();
            let (repo, path) = (repo.id.clone(), path.clone());
            let stale = StaleLine { repo, path, line: line as u32, text, finding, proposal };
            // One alert for each name, at its first line.
            if !out.iter().any(|known| known.path == stale.path && known.finding == stale.finding) {
                out.push(stale);
            }
        };
        if let Some(days) = unused_days(&source, &path, history) {
            let globs = source.globs.as_ref().map(|globs| globs.join(", "));
            add(1, &globs.unwrap_or_else(|| source.title.clone()), Finding::NeverLoaded { days });
        }
        let Ok(text) = fs::read_to_string(&source.file) else { continue };
        let bases = [base, folder_of(&path), ""];
        let prose = markdown::prose(&text);
        let mut fence: Option<(String, bool)> = None;
        for (at, (line, plain)) in text.lines().zip(prose.lines()).enumerate() {
            let number = at + 1;
            let mark = markdown::fence_of(line);
            match (&fence, mark) {
                (Some((open, _)), Some(close)) if close.starts_with(open.as_str()) => fence = None,
                (None, Some(open)) => {
                    let language = line.trim_start().trim_start_matches(['`', '~']).trim();
                    fence = Some((open.to_string(), commands::is_shell(language)));
                }
                (Some((_, true)), _) => {
                    commands
                        .check(line, &text, &bases, &paths)
                        .into_iter()
                        .for_each(|finding| add(number, line, finding));
                }
                (Some(_), _) => {}
                (None, None) => {
                    for span in markdown::spans(line) {
                        commands
                            .check(span, &text, &bases, &paths)
                            .into_iter()
                            .for_each(|finding| add(number, line, finding));
                    }
                    for name in paths.missing(line, plain, &bases) {
                        add(number, line, Finding::MissingFile { name });
                    }
                    if let Some(by) = claims::no_tests(plain).and_then(|kind| claims::test_file(&tree, base, kind)) {
                        add(number, line, Finding::Contradicted { by });
                    }
                }
            }
        }
    }
    out
}

/// The line with the new place of the file. Only one file of the repository can have its name.
fn moved(tree: &Tree, base: &str, line: &str, name: &str) -> Option<String> {
    let last = name.rsplit('/').next()?;
    let mut same = tree.files.iter().filter(|file| file.rsplit('/').next() == Some(last));
    let (Some(found), None) = (same.next(), same.next()) else { return None };
    let found = found.strip_prefix(base).and_then(|rest| rest.strip_prefix('/')).unwrap_or(found);
    let is_clear = line.matches(name).count() == 1 && line.chars().count() <= MAX_TEXT;
    is_clear.then(|| line.trim_end().replace(name, found))
}

/// The days without a load, if the rule waits for a file to load and if the repository was in use.
fn unused_days(source: &Source, path: &str, history: &History) -> Option<u32> {
    let waits = source.globs.as_ref().is_some_and(|globs| !Globs::new(globs).always())
        || matches!(source.zone, Zone::Folder(_));
    if !waits || history.sessions < MIN_SESSIONS {
        return None;
    }
    let written = fs::metadata(&source.file).and_then(|meta| meta.modified()).ok()?;
    let written = Timestamp(written.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64);
    let last = history.loads.get(path).copied().unwrap_or_default().max(history.since).max(written);
    let idle = history.now.since(last);
    (idle >= UNUSED_AFTER).then_some((idle.as_secs() / 86_400) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;
    use protocol::fixtures;

    const DAY: Duration = Duration::from_secs(86_400);

    fn check_all(files: &[(&str, &str)], history: &History) -> Vec<(String, u32, Finding)> {
        let dir = Files::new(files);
        let repo = fixtures::repo("shop", dir.join("repo"));
        let found = check(&dir.join("home"), &repo, history);
        found.into_iter().map(|line| (line.path, line.line, line.finding)).collect()
    }

    #[test]
    fn each_kind_of_stale_line_with_its_place() {
        let text = "# Shop\n\nThe repository has no tests.\n- `src/gone.ts`: the client\n\n```bash\nnpm run build\nnpm run gone\n\
                    ```\n\nRun `make all`, then `npm run build`.\n```ts\nimport './src/never.ts'\n```\n";
        let found = check_all(
            &[
                ("home/.claude/CLAUDE.md", "`src/not-checked.ts`"),
                ("repo/CLAUDE.md", text),
                ("repo/package.json", r#"{"scripts":{"build":"x"}}"#),
                ("repo/src/a.test.ts", ""),
                ("repo/src/CLAUDE.md", "See `a.test.ts` and `b.ts`."),
            ],
            &History::default(),
        );
        let file = |name: &str| Finding::MissingFile { name: name.into() };
        let command = |name: &str| Finding::MissingCommand { name: name.into() };
        assert_eq!(
            found,
            [
                ("CLAUDE.md".into(), 3, Finding::Contradicted { by: "src/a.test.ts".into() }),
                ("CLAUDE.md".into(), 4, file("src/gone.ts")),
                ("CLAUDE.md".into(), 8, command("npm run gone")),
                ("CLAUDE.md".into(), 11, command("make all")),
                ("src/CLAUDE.md".into(), 1, file("b.ts")),
            ]
        );
    }

    #[test]
    fn a_file_that_moved_gives_the_new_line() {
        let dir = Files::new(&[
            ("repo/CLAUDE.md", "  - `src/client.ts`: the client\n- `src/gone.ts`: nothing\n- `src/two.ts`: a doubt\n"),
            ("repo/lib/client.ts", ""),
            ("repo/lib/two.ts", ""),
            ("repo/app/two.ts", ""),
            ("repo/src/a.ts", ""),
        ]);
        let found = check(&dir.join("home"), &fixtures::repo("shop", dir.join("repo")), &History::default());
        let proposals: Vec<_> = found.into_iter().map(|line| line.proposal).collect();
        assert_eq!(proposals, [Some("  - `lib/client.ts`: the client".into()), None, None]);
    }

    #[test]
    fn a_rule_that_never_loads_in_a_repository_in_use() {
        let files = [
            ("repo/CLAUDE.md", "x"),
            ("repo/.claude/rules/api.md", "---\npaths: \"api/**\"\n---\nx"),
            ("repo/.claude/rules/web.md", "---\npaths: \"web/**\"\n---\nx"),
            ("repo/.claude/rules/all.md", "---\npaths: \"**\"\n---\nx"),
        ];
        // The files are written after this line, so the hour keeps 45 full days.
        let now = Timestamp::now() + DAY * 45 + Duration::from_secs(3600);
        let history = History {
            loads: BTreeMap::from([(".claude/rules/web.md".into(), now - DAY)]),
            since: Timestamp(0),
            sessions: 20,
            now,
        };
        let found = check_all(&files, &history);
        assert_eq!(found, [(".claude/rules/api.md".into(), 1, Finding::NeverLoaded { days: 45 })]);
        assert!(check_all(&files, &History { sessions: 2, ..history.clone() }).is_empty());
        assert!(check_all(&files, &History { since: now - DAY * 3, ..history.clone() }).is_empty());
        assert!(check_all(&files, &History { now: Timestamp::now() + DAY * 20, ..history }).is_empty());
    }
}
