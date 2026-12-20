//! Code that a file can only have less of. A list gives the count of each file, and a file outside the list has none.

use crate::{
    Finding,
    check::{matches, split},
    config::Ratchet,
    source::Source,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

/// The lines of the code in a file, outside its tests. `div()` is not in `.div()` or in `fn div()`.
fn places(source: &Source, pattern: &[String]) -> Vec<usize> {
    let after = |index: usize| index.checked_sub(1).and_then(|before| source.tokens.get(before));
    source
        .code()
        .filter(|(index, _)| matches(source.tokens.get(*index..).unwrap_or_default(), pattern))
        .filter(|(index, _)| !after(*index).is_some_and(|before| before.text == "." || before.text == "fn"))
        .map(|(_, token)| token.line)
        .collect()
}

/// Checks the sources against the list. With `complete`, the sources are the whole repository, so a file of the list
/// that is not among them is gone.
pub fn check(ratchet: &Ratchet, list: &str, sources: &[Source], complete: bool, findings: &mut Vec<Finding>) {
    let name = ratchet.known.display();
    let mut add = |path: PathBuf, line: usize, message: String| {
        findings.push(Finding { path, line, rule: ratchet.name.clone(), message });
    };
    let mut known = BTreeMap::new();
    for (index, line) in list.lines().enumerate().filter(|(_, line)| !line.starts_with('#') && !line.trim().is_empty())
    {
        match line.split_once(' ').and_then(|(count, path)| Some((count.parse::<usize>().ok()?, path))) {
            Some((count, path)) => drop(known.insert(PathBuf::from(path), (count, index + 1))),
            None => add(ratchet.known.clone(), index + 1, "This line is not `<count> <path>`. Correct it.".into()),
        }
    }

    let pattern = split(&ratchet.code);
    let code = &ratchet.code;
    let mut seen = BTreeSet::new();
    for source in sources.iter().filter(|source| ratchet.only.contains(&source.package)) {
        seen.insert(source.path.clone());
        let lines = places(source, &pattern);
        let limit = known.get(&source.path).map_or(0, |(count, _)| *count);
        let found = lines.len();
        if let Some(line) = lines.get(limit) {
            let why = &ratchet.why;
            add(
                source.path.clone(),
                *line,
                format!("This file has {found} `{code}`, and {name} allows {limit}. {why}"),
            );
        } else if found < limit {
            let message = format!(
                "This file has {found} `{code}`, fewer than the {limit} of {name}. Write {found} there, or remove the \
                 line at 0."
            );
            add(source.path.clone(), 1, message);
        }
    }
    if complete {
        for (path, (_, line)) in known.iter().filter(|(path, _)| !seen.contains(*path)) {
            let message =
                format!("{} is not a Rust file of {}. Remove its line.", path.display(), ratchet.only.join(", "));
            add(ratchet.known.clone(), *line, message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratchet() -> Ratchet {
        Ratchet {
            name: "div".into(),
            code: "div()".into(),
            only: vec!["window".into()],
            known: "tools/divs.known".into(),
            why: "Use a part.".into(),
        }
    }

    fn run(list: &str, files: &[(&str, &str)], complete: bool) -> Vec<(String, usize, String)> {
        let sources: Vec<Source> = files
            .iter()
            .map(|(path, text)| Source::parse((*path).into(), "window".into(), (*text).into()).unwrap())
            .collect();
        let mut findings = Vec::new();
        check(&ratchet(), list, &sources, complete, &mut findings);
        findings
            .into_iter()
            .map(|finding| (finding.path.display().to_string(), finding.line, finding.message))
            .collect()
    }

    const TWO: &str = "fn a() {\n    div().child(div());\n    x.div();\n}\nfn div() {}\n#[cfg(test)]\nmod tests { fn b() { div(); } }\n";

    #[test]
    fn a_file_keeps_its_count() {
        assert_eq!(run("# a comment\n2 a.rs\n", &[("a.rs", TWO)], true), []);
    }

    #[test]
    fn a_file_with_more_is_told_where() {
        let found = run("1 a.rs\n", &[("a.rs", TWO)], true);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].0.as_str(), found[0].1), ("a.rs", 2));
        assert!(found[0].2.contains("has 2 `div()`, and tools/divs.known allows 1. Use a part."), "{found:?}");
        assert_eq!(run("", &[("b.rs", "fn a() { div(); }")], true)[0].1, 1, "a file outside the list has none");
    }

    #[test]
    fn a_file_with_fewer_asks_for_its_new_count() {
        let found = run("3 a.rs\n", &[("a.rs", TWO)], true);
        assert!(found[0].2.contains("fewer than the 3 of tools/divs.known. Write 2 there"), "{found:?}");
    }

    #[test]
    fn a_line_of_a_file_that_is_gone_goes_only_when_all_the_files_are_read() {
        let found = run("2 a.rs\n4 gone.rs\n", &[("a.rs", TWO)], true);
        assert_eq!(
            found,
            [("tools/divs.known".into(), 2, "gone.rs is not a Rust file of window. Remove its line.".into())]
        );
        assert_eq!(run("2 a.rs\n4 gone.rs\n", &[("a.rs", TWO)], false), []);
    }

    #[test]
    fn a_line_without_a_count_is_told() {
        assert_eq!(run("a.rs\n2 a.rs\n", &[("a.rs", TWO)], true)[0].1, 1);
    }
}
