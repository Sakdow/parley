//! What Claude reads in a folder, and the folders that have a rule.

use crate::{
    Globs,
    place::{folder_of, within},
    settings::Settings,
    sources::{Reader, Source, Zone},
    tree::Tree,
};
use protocol::{Decision, DecisionId, DecisionKind, FolderContext, Layer, LayerKind, Repo, RuleMark, RuleReach};
use std::{collections::BTreeMap, path::Path};

/// The layers from the most general to the most specific. `open` holds the decisions about rules that wait for the user.
#[tracing::instrument(skip_all, fields(depth = folder.split('/').count()))]
/// `tree` is the tree of the whole repository.
pub fn folder_context(home: &Path, repo: &Repo, folder: &str, open: &[Decision], tree: &Tree) -> FolderContext {
    let folder = folder.trim_matches('/');
    let chain = chain(folder);
    let mut reader = Reader::new(home, &Settings::read(home, Some(&repo.path)));
    reader.personal();
    reader.repo(&repo.path, &chain);
    let show = |source: &Source| crate::place::shown(&source.file, home, std::slice::from_ref(repo));
    let stale = |path: &str| stale_decision(repo, open, path);

    let mut personal = Layer { kind: LayerKind::Personal, paths: Vec::new(), bytes: 0, decision: None };
    let (mut common, mut own, mut patterns) = (Vec::new(), Vec::new(), Vec::new());
    for source in &reader.found {
        let path = show(source);
        if source.globs.is_some() {
            if applies(source, folder, &chain, tree) {
                let globs = match source.reach(&repo.name) {
                    RuleReach::Paths { globs, .. } => globs,
                    _ => Vec::new(),
                };
                patterns.push(layer(LayerKind::Pattern { globs }, source.bytes, stale(&path), path));
            }
            continue;
        }
        match &source.zone {
            Zone::Personal => {
                personal.bytes = personal.bytes.saturating_add(source.bytes);
                personal.paths.push(path);
            }
            Zone::Repo => common.push(layer(LayerKind::Repo, source.bytes, stale(&path), path)),
            Zone::Folder(_) => own.push(layer(LayerKind::Folder, source.bytes, stale(&path), path)),
        }
    }
    let proposed = open.iter().filter(|decision| decision.is_open()).filter_map(|decision| match &decision.kind {
        DecisionKind::Rule(rule) if rule.repo == repo.id && within(folder, rule.folder.trim_matches('/')) => {
            let bytes = u32::try_from(rule.text.len()).unwrap_or(u32::MAX);
            Some(layer(LayerKind::Proposed, bytes, Some(decision.id.clone()), rule.path.clone()))
        }
        _ => None,
    });
    let layers = Some(personal).filter(|layer| !layer.paths.is_empty()).into_iter();
    let layers = layers.chain(common).chain(own).chain(patterns).chain(proposed).collect();
    FolderContext { repo: repo.id.clone(), folder: folder.to_string(), layers }
}

/// The folders of a repository that have a rule. The empty string is the root.
#[tracing::instrument(skip_all)]
pub fn marks(home: &Path, repo: &Repo, open: &[Decision], tree: &Tree) -> BTreeMap<String, RuleMark> {
    let mut reader = Reader::new(home, &Settings::read(home, Some(&repo.path)));
    reader.repo(&repo.path, &tree.folders);
    let inside: Vec<(String, &Source)> =
        reader.found.iter().filter_map(|source| Some((source.in_repo(&repo.path)?, source))).collect();
    let mut out = BTreeMap::new();
    for (_, source) in &inside {
        for folder in places(source, &tree.folders) {
            out.insert(folder, RuleMark::Covered);
        }
    }
    for decision in open.iter().filter(|decision| decision.is_open()) {
        let waiting = match &decision.kind {
            DecisionKind::Rule(rule) if rule.repo == repo.id => vec![rule.folder.trim_matches('/').to_string()],
            DecisionKind::Stale(line) if line.repo == repo.id => {
                let source = inside.iter().find(|(path, _)| *path == line.path);
                source.map_or_else(|| vec![folder_of(&line.path).into()], |(_, source)| places(source, &tree.folders))
            }
            _ => continue,
        };
        out.extend(waiting.into_iter().map(|folder| (folder, RuleMark::Waiting)));
    }
    out
}

fn places(source: &Source, folders: &[String]) -> Vec<String> {
    match (&source.zone, &source.globs) {
        (Zone::Folder(folder), _) => vec![folder.clone()],
        (_, Some(globs)) => Globs::new(globs).folders(folders).into_iter().map(String::from).collect(),
        (_, None) => vec![String::new()],
    }
}

fn layer(kind: LayerKind, bytes: u32, decision: Option<DecisionId>, path: String) -> Layer {
    Layer { kind, paths: vec![path], bytes, decision }
}

/// A rule applies in a folder if it matches a file of this folder. A rule that names this folder or a folder above it
/// also applies if the only files that match are deeper.
fn applies(source: &Source, folder: &str, chain: &[String], tree: &Tree) -> bool {
    let Some(raw) = &source.globs else { return true };
    let globs = Globs::new(raw);
    let matches = |file: &String| source.local(file).is_some_and(|file| globs.matches(file));
    if tree.direct(folder).any(matches) {
        return true;
    }
    let named = match &source.zone {
        Zone::Folder(_) => true,
        _ => !globs.folders(chain).is_empty(),
    };
    named && (tree.below(folder).any(matches) || matches(&format!("{folder}/_")))
}

/// The folder and the ones above it, from the root.
fn chain(folder: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    out.extend(folder.match_indices('/').map(|(at, _)| folder[..at].to_string()));
    if !folder.is_empty() {
        out.push(folder.to_string());
    }
    out
}

fn stale_decision(repo: &Repo, open: &[Decision], path: &str) -> Option<DecisionId> {
    let about = |decision: &&Decision| match &decision.kind {
        DecisionKind::Stale(line) => decision.is_open() && line.repo == repo.id && line.path == path,
        _ => false,
    };
    open.iter().find(about).map(|decision| decision.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;
    use protocol::{Answer, Finding, ProposedRule, StaleLine, fixtures};

    fn whole(repo: &Repo) -> Tree {
        Tree::read(&repo.path, "")
    }

    fn rule(paths: &str) -> String {
        format!("---\npaths: \"{paths}\"\n---\n# R\n")
    }

    fn setup() -> (Files, Repo) {
        let dir = Files::new(&[
            ("home/.claude/rules/a.md", "aaaa"),
            ("home/.claude/rules/b.md", "bb"),
            ("home/.claude/rules/py.md", &rule("**/*.py")),
            ("repo/CLAUDE.md", "# Shop"),
            ("repo/.claude/rules/all.md", "all"),
            ("repo/.claude/rules/api.md", &rule("src/api/**/*.ts")),
            ("repo/.claude/rules/ts.md", &rule("*.ts")),
            ("repo/.claude/rules/docs.md", &rule("docs/*.md")),
            ("repo/src/CLAUDE.md", "src"),
            ("repo/src/main.ts", ""),
            ("repo/src/api/v1/a.ts", ""),
            ("repo/docs/a.md", ""),
            ("repo/tools/x.py", ""),
        ]);
        let repo = fixtures::repo("shop", dir.join("repo"));
        (dir, repo)
    }

    fn decision(id: &str, kind: DecisionKind) -> Decision {
        Decision { kind, ..fixtures::decision(id, &fixtures::thread("th")) }
    }

    fn proposed(repo: &Repo, folder: &str) -> DecisionKind {
        DecisionKind::Rule(ProposedRule {
            repo: repo.id.clone(),
            folder: folder.into(),
            path: ".claude/rules/new.md".into(),
            text: "12345".into(),
            reason: String::new(),
            covers: 1,
        })
    }

    fn stale(repo: &Repo, path: &str) -> DecisionKind {
        DecisionKind::Stale(StaleLine {
            repo: repo.id.clone(),
            path: path.into(),
            line: 1,
            text: String::new(),
            finding: Finding::NeverLoaded { days: 40 },
            proposal: None,
        })
    }

    #[test]
    fn layers_from_the_most_general_to_the_most_specific() {
        let (dir, repo) = setup();
        let open = [decision("d1", proposed(&repo, "src")), decision("d2", stale(&repo, "src/CLAUDE.md"))];
        let context = folder_context(&dir.join("home"), &repo, "src/api/", &open, &whole(&repo));
        let shown: Vec<(&LayerKind, &str, Option<&str>)> = context
            .layers
            .iter()
            .map(|l| (&l.kind, l.paths[0].as_str(), l.decision.as_ref().map(|d| d.as_str())))
            .collect();
        let pattern = |glob: &str| LayerKind::Pattern { globs: vec![glob.into()] };
        assert_eq!(
            shown,
            [
                (&LayerKind::Personal, "~/.claude/rules/a.md", None),
                (&LayerKind::Repo, "CLAUDE.md", None),
                (&LayerKind::Repo, ".claude/rules/all.md", None),
                (&LayerKind::Folder, "src/CLAUDE.md", Some("d2")),
                (&pattern("src/api/**/*.ts"), ".claude/rules/api.md", None),
                (&pattern("*.ts"), ".claude/rules/ts.md", None),
                (&LayerKind::Proposed, ".claude/rules/new.md", Some("d1")),
            ]
        );
        assert_eq!(
            (context.folder.as_str(), context.layers[0].paths.len(), context.layers[0].bytes),
            ("src/api", 2, 6)
        );
    }

    #[test]
    fn a_folder_shows_only_the_patterns_that_concern_it() {
        let (dir, repo) = setup();
        let patterns = |folder: &str| -> Vec<String> {
            let context = folder_context(&dir.join("home"), &repo, folder, &[], &whole(&repo));
            let only = context.layers.into_iter().filter(|layer| matches!(layer.kind, LayerKind::Pattern { .. }));
            only.map(|layer| layer.paths[0].clone()).collect()
        };
        assert_eq!(patterns("src"), [".claude/rules/ts.md"]);
        assert_eq!(patterns("docs"), [".claude/rules/docs.md"]);
        assert_eq!(patterns("tools"), ["~/.claude/rules/py.md"]);
        assert_eq!(patterns("missing"), Vec::<String>::new());
    }

    #[test]
    fn an_answered_decision_is_not_a_layer() {
        let (dir, repo) = setup();
        let mut done = decision("d1", proposed(&repo, ""));
        done.answer = Some(Answer::Dismiss);
        let context = folder_context(&dir.join("home"), &repo, "", &[done.clone()], &whole(&repo));
        assert!(context.layers.iter().all(|layer| layer.kind != LayerKind::Proposed));
        assert_eq!(marks(&dir.join("home"), &repo, &[done], &whole(&repo))[""], RuleMark::Covered);
    }

    #[test]
    fn marks_show_where_a_rule_is() {
        let (dir, repo) = setup();
        let open = [decision("d1", proposed(&repo, "tools")), decision("d2", stale(&repo, ".claude/rules/docs.md"))];
        let marks = marks(&dir.join("home"), &repo, &open, &whole(&repo));
        let shown: Vec<(&str, RuleMark)> = marks.iter().map(|(folder, mark)| (folder.as_str(), *mark)).collect();
        use RuleMark::{Covered, Waiting};
        assert_eq!(
            shown,
            [("", Covered), ("docs", Waiting), ("src", Covered), ("src/api", Covered), ("tools", Waiting)]
        );
    }

    #[test]
    fn a_repository_without_rules_has_no_mark() {
        let dir = Files::new(&[("repo/a.ts", "")]);
        let repo = fixtures::repo("shop", dir.join("repo"));
        assert!(marks(&dir.join("home"), &repo, &[], &whole(&repo)).is_empty());
        assert!(folder_context(&dir.join("home"), &repo, "", &[], &whole(&repo)).layers.is_empty());
    }
}
