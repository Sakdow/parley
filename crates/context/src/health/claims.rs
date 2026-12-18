use crate::{place::within, tree::Tree};
use regex::Regex;
use std::sync::LazyLock;

static CLAIM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        (?:\bno\s+(?:(?:automated|(?P<a>unit|integration|e2e|end-to-end))\s+)?
            tests?(?:\s+(?:suites?|files?))?
        |(?:\bdo(?:es)?\s+not|\bdo(?:es)?n['’]t|\bwithout)\s+(?:have\s+)?(?:any\s+)?(?:automated\s+)?
            (?:(?P<b>unit|integration|e2e|end-to-end)\s+)?tests?
        |\b(?:pas|aucune?|sans)\s+(?:encore\s+)?(?:suite\s+)?(?:de\s+|d['’])?tests?(?:\s+(?P<c>unitaires?|d['’]int[ée]gration))?)
        (?P<rest>.*)",
    )
    .expect("a valid expression")
});
/// The line says when something occurs, or asks for something. It does not describe the repository.
static CONDITION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(if|when|unless|until|ensure|make sure|never|avoid|accept|merge|allow|commit|ship|si|quand|lorsque|jamais|éviter|accepter|livrer)\b",
    )
    .expect("a valid expression")
});
static END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^\s*(?:$|[.,;:!)(—–-]|(?:yet|exist|in|here|for now|configured|at all|so|and|but|or|currently|at the moment|dans|ici|pour l|pour le moment|encore|actuellement|et|mais|ni|car|donc)\b)",
    )
    .expect("a valid expression")
});

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tests {
    Any,
    Unit,
    Integration,
}

/// The line says that the repository has no test.
pub(super) fn no_tests(line: &str) -> Option<Tests> {
    let found = CLAIM.captures(line)?;
    let start = found.get(0)?.start();
    if CONDITION.is_match(&line[..start]) || !END.is_match(found.name("rest")?.as_str()) {
        return None;
    }
    let kind = ["a", "b", "c"].iter().find_map(|name| found.name(name)).map(|kind| kind.as_str().to_lowercase());
    Some(match kind.as_deref() {
        None => Tests::Any,
        Some(kind) if kind.starts_with("unit") => Tests::Unit,
        Some(_) => Tests::Integration,
    })
}

/// The first test file of a folder.
pub(super) fn test_file(tree: &Tree, folder: &str, kind: Tests) -> Option<String> {
    let special =
        |file: &str| ["integration", "e2e", "end-to-end"].iter().any(|word| file.to_lowercase().contains(word));
    tree.files
        .iter()
        .filter(|file| within(crate::place::folder_of(file), folder) && is_test(file))
        .find(|file| match kind {
            Tests::Any => true,
            Tests::Unit => !special(file),
            Tests::Integration => special(file),
        })
        .cloned()
}

fn is_test(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    let code = [
        "py", "ts", "tsx", "mts", "js", "jsx", "mjs", "cjs", "go", "rs", "rb", "java", "kt", "php", "cs", "sh", "bats",
    ];
    if !code.contains(&ext) || path.split('/').any(|part| part == "fixtures" || part == "testdata") {
        return false;
    }
    let marked = stem.starts_with("test_")
        || ["_test", "_spec", ".test", ".spec"].iter().any(|end| stem.ends_with(end))
        || (["java", "kt", "php", "cs"].contains(&ext) && (stem.ends_with("Test") || stem.ends_with("Tests")))
        || ext == "bats";
    let helper = ["__init__", "conftest", "setup", "helpers", "utils", "mod", "index"].contains(&stem);
    marked
        || (!helper && path.split('/').rev().skip(1).any(|part| ["tests", "test", "__tests__", "spec"].contains(&part)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_about_the_repository() {
        for line in [
            "This repository has no tests.",
            "There are no automated tests yet",
            "No tests, no linter.",
            "It does not have tests",
            "The project doesn't have any tests.",
            "There is no test suite in this repo",
            "Il n'y a pas de tests dans ce repo.",
            "Ce repo n'a aucun test.",
            "Pas encore de tests",
            "Un repo sans tests.",
        ] {
            assert_eq!(no_tests(line), Some(Tests::Any), "{line}");
        }
        assert_eq!(no_tests("There are no unit tests."), Some(Tests::Unit));
        assert_eq!(no_tests("No integration tests yet"), Some(Tests::Integration));
        assert_eq!(no_tests("Pas de tests d'intégration."), Some(Tests::Integration));
    }

    #[test]
    fn other_lines_about_tests() {
        for line in [
            "If there are no tests, write one.",
            "Never merge a change that has no tests.",
            "no tests needed for a typo",
            "No test should call the network",
            "The command fails when no tests match.",
            "Pas de test réseau",
            "Si un module n'a pas de tests, le dire.",
            "Run the tests without a network",
            "the fastest tests",
            "No test runner, start each file with `node`",
            "- no test framework configured",
            "no latest version",
        ] {
            assert_eq!(no_tests(line), None, "{line}");
        }
    }

    #[test]
    fn test_files_of_many_languages() {
        for file in [
            "a/b_test.go",
            "tests/test_a.py",
            "src/a.test.tsx",
            "src/a.spec.ts",
            "tests/api.rs",
            "src/__tests__/a.js",
            "ATest.java",
            "t/a.bats",
        ] {
            assert!(is_test(file), "{file}");
        }
        for file in [
            "src/latest.py",
            "src/contest.ts",
            "tests/data.json",
            "tests/fixtures/a.py",
            "tests/conftest.py",
            "test.md",
        ] {
            assert!(!is_test(file), "{file}");
        }
        let tree = Tree { folders: vec![], files: vec!["web/a.test.ts".into(), "web/e2e/b.test.ts".into()] };
        assert_eq!(test_file(&tree, "", Tests::Integration).as_deref(), Some("web/e2e/b.test.ts"));
        assert_eq!(test_file(&tree, "web", Tests::Unit).as_deref(), Some("web/a.test.ts"));
        assert_eq!(test_file(&tree, "api", Tests::Any), None);
    }
}
