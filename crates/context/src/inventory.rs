use crate::{
    place::shown,
    settings::Settings,
    skills::{self, KnownSkill},
    sources::{self, Reader, Source},
    tree::Tree,
};
use protocol::{Repo, Rule};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

/// A rule file and the path that Claude Code gives it in its hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownRule {
    pub rule: Rule,
    /// The absolute path behind the symbolic links.
    pub file: PathBuf,
}

/// All that Claude Code can load for a set of repositories.
#[derive(Debug, Clone)]
pub struct Inventory {
    pub skills: Vec<KnownSkill>,
    pub rules: Vec<KnownRule>,
    pub(crate) home: PathBuf,
    pub(crate) repos: Vec<Repo>,
}

/// Reads the front matter of each skill and the content of each rule. `home` is the home folder of the user.
pub fn inventory(home: &Path, repos: &[Repo]) -> Inventory {
    let trees: Vec<(Repo, Arc<Tree>)> =
        repos.iter().map(|repo| (repo.clone(), Arc::new(Tree::read(&repo.path, "")))).collect();
    inventory_of(home, &trees)
}

/// [`inventory`] with the trees that the caller already has.
#[tracing::instrument(skip_all, fields(repos = trees.len()))]
pub fn inventory_of(home: &Path, trees: &[(Repo, Arc<Tree>)]) -> Inventory {
    let repos: Vec<Repo> = trees.iter().map(|(repo, _)| repo.clone()).collect();
    let repos = repos.as_slice();
    let mut found: Vec<(Source, Option<&Repo>)> = Vec::new();
    let mut places: HashMap<PathBuf, usize> = HashMap::new();
    for (repo, tree) in trees {
        for source in sources::of_repo(home, &repo.path, tree) {
            // A repository can hold another one. Only the closest one knows the reach of the file.
            let owner = repos
                .iter()
                .filter(|other| source.file.starts_with(&other.path))
                .max_by_key(|other| other.path.components().count());
            let mine = owner.is_none_or(|owner| owner.id == repo.id);
            match places.get(&source.real) {
                Some(&at) if mine => found[at] = (source, Some(repo)),
                Some(_) => {}
                None => {
                    places.insert(source.real.clone(), found.len());
                    found.push((source, owner.or(Some(repo))));
                }
            }
        }
    }
    if repos.is_empty() {
        let mut reader = Reader::new(home, &Settings::read(home, None));
        reader.personal();
        found.extend(reader.found.into_iter().map(|source| (source, None)));
    }
    let rules = found.into_iter().map(|(source, repo)| KnownRule {
        rule: Rule {
            path: shown(&source.file, home, repos),
            scope: source.reach(repo.map_or("", |repo| &repo.name)),
            title: source.title,
            bytes: source.bytes,
            loaded: false,
            cause: None,
        },
        file: source.real,
    });
    Inventory {
        rules: rules.collect(),
        skills: skills::all(home, trees),
        home: home.to_path_buf(),
        repos: repos.to_vec(),
    }
}

impl Inventory {
    pub(crate) fn shown(&self, path: &Path) -> String {
        shown(path, &self.home, &self.repos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;
    use protocol::{RuleReach, fixtures::repo};

    #[test]
    fn each_file_belongs_to_the_closest_repository() {
        let dir = Files::new(&[
            ("home/.claude/rules/me.md", "# Me"),
            ("all/CLAUDE.md", "# All"),
            ("all/libs/CLAUDE.md", "# Libs"),
            ("all/libs/one/CLAUDE.md", "# One"),
            ("all/libs/one/src/CLAUDE.md", "# Src"),
        ]);
        let inner = repo("one", dir.join("all/libs/one"));
        let outer = repo("all", dir.join("all"));
        for repos in [[inner.clone(), outer.clone()], [outer, inner]] {
            let known = inventory(&dir.join("home"), &repos);
            let scope = |title: &str| known.rules.iter().find(|r| r.rule.title == title).unwrap().rule.clone();
            assert_eq!(known.rules.len(), 5);
            assert_eq!(scope("Me").scope, RuleReach::Everywhere);
            assert_eq!(scope("Me").path, "~/.claude/rules/me.md");
            assert_eq!(scope("All").scope, RuleReach::Repo { name: "all".into() });
            assert_eq!(scope("Libs").scope, RuleReach::Paths { repo: "all".into(), globs: vec!["libs/**".into()] });
            assert_eq!(scope("One").scope, RuleReach::Repo { name: "one".into() });
            assert_eq!(scope("Src").path, "src/CLAUDE.md");
        }
    }

    #[test]
    fn without_a_repository_only_the_files_of_the_user() {
        let dir =
            Files::new(&[("home/.claude/CLAUDE.md", "x"), ("home/.claude/skills/a/SKILL.md", "---\nname: b\n---\n")]);
        let known = inventory(&dir.join("home"), &[]);
        assert_eq!((known.rules.len(), known.skills.len()), (1, 1));
        assert_eq!(known.rules[0].rule.title, "CLAUDE");
        let nothing = inventory(&dir.join("nobody"), &[repo("gone", dir.join("gone"))]);
        assert!(nothing.rules.is_empty() && nothing.skills.is_empty());
    }
}
