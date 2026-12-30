//! A case file: the text that an eval sends, what it measures, and its cases.

use crate::check::Check;
use anyhow::{Context as _, Result, bail, ensure};
use prompts::{
    Original,
    template::{self, Values},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// One file for each eval, so `./dev eval` finds them from any folder.
pub fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("cases")
}

/// The names of the evals and their files, in alphabetical order.
pub fn all() -> Result<Vec<(String, PathBuf)>> {
    let mut evals = Vec::new();
    for entry in fs::read_dir(folder()).context("cannot read the folder of the cases")? {
        let path = entry?.path();
        let name = path.file_stem().and_then(|stem| stem.to_str()).map(str::to_owned);
        if let Some(name) = name.filter(|_| path.extension().is_some_and(|extension| extension == "toml")) {
            evals.push((name, path));
        }
    }
    evals.sort();
    Ok(evals)
}

#[derive(Debug, Deserialize)]
pub struct Suite {
    /// The key of the text in `prompts::ALL`.
    pub prompt: String,
    pub measures: String,
    /// The checks of every case.
    #[serde(default)]
    pub checks: Vec<Check>,
    #[serde(rename = "case")]
    pub cases: Vec<Case>,
}

#[derive(Debug, Deserialize)]
pub struct Case {
    pub id: String,
    /// The bad experience that the case replays, or the promise of the text that it guards.
    pub source: String,
    /// The values of the template. A value that the case does not give is empty.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    pub checks: Vec<Check>,
}

impl Suite {
    pub fn read(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("cannot read {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let suite: Self = toml::from_str(text)?;
        suite.validate()?;
        Ok(suite)
    }

    fn validate(&self) -> Result<()> {
        ensure!(!self.measures.trim().is_empty(), "the file does not say what it measures");
        ensure!(!self.cases.is_empty(), "the file has no case");
        let mut ids = BTreeSet::new();
        for case in &self.cases {
            ensure!(ids.insert(case.id.as_str()), "two cases have the id `{}`", case.id);
            ensure!(!case.source.trim().is_empty(), "the case `{}` has no source", case.id);
            ensure!(!case.checks.is_empty(), "the case `{}` has no check", case.id);
            self.render(case)?;
        }
        Ok(())
    }

    fn original(&self) -> Result<&'static Original> {
        let found = prompts::ALL.iter().copied().find(|original| original.key == self.prompt);
        found.with_context(|| format!("no text has the key `{}`", self.prompt))
    }

    /// What Claude receives for this case. The text is the original in the binary, never the one of the user.
    pub fn render(&self, case: &Case) -> Result<String> {
        let original = self.original()?;
        if let Some(unknown) = case.values.keys().find(|name| !original.values.iter().any(|value| value.name == *name))
        {
            bail!("the case `{}` gives `{unknown}`, and the text `{}` has no such value", case.id, original.key);
        }
        let mut values = Values::default();
        for value in original.values {
            let given = case.values.get(value.name);
            ensure!(given.is_some() || !value.needed, "the case `{}` needs the value `{}`", case.id, value.name);
            values = values.with(value.name, given.cloned().unwrap_or_default());
        }
        template::render(original.text, &values).with_context(|| format!("the text `{}` does not render", original.key))
    }

    /// The checks of every case, then the ones of this case.
    pub fn checks<'a>(&'a self, case: &'a Case) -> impl Iterator<Item = &'a Check> {
        self.checks.iter().chain(&case.checks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A change of a text or of its values can break the eval that names it. This test shows it before a paid run.
    #[test]
    fn each_case_file_matches_the_text_that_it_names() {
        let evals = all().unwrap();
        assert!(!evals.is_empty());
        for (name, path) in evals {
            Suite::read(&path).unwrap_or_else(|error| panic!("{name}: {error:#}"));
        }
    }

    const ONE_CHECK: &str = "{ max_words = 1 }";

    fn file(values: &str, checks: &str) -> String {
        let case = |id: &str| {
            format!("[[case]]\nid = \"{id}\"\nsource = \"s\"\nchecks = [{checks}]\nvalues = {{ {values} }}\n")
        };
        format!("prompt = \"shorten\"\nmeasures = \"m\"\n{}{}", case("a"), case("b"))
    }

    fn fault(text: &str) -> String {
        format!("{:#}", Suite::parse(text).unwrap_err())
    }

    #[test]
    fn a_case_file_that_does_not_match_its_text_is_refused() {
        let good = file("message = \"x\"", ONE_CHECK);
        assert!(Suite::parse(&good).is_ok());
        assert!(fault(&file("message = \"x\", messages = \"y\"", ONE_CHECK)).contains("`messages`"));
        assert!(fault(&file("", ONE_CHECK)).contains("needs the value `message`"));
        assert!(fault(&file("message = \"x\"", "")).contains("has no check"));
        assert!(fault(&good.replace("id = \"b\"", "id = \"a\"")).contains("two cases have the id `a`"));
        assert!(fault(&good.replace("shorten", "lengthen")).contains("no text has the key `lengthen`"));
        assert!(fault(&good.replace("source = \"s\"", "source = \" \"")).contains("no source"));
    }

    #[test]
    fn a_value_that_the_case_does_not_give_is_empty() {
        let values = "message = \"Rename `a`.\", folder = \"In `/app`.\"";
        let suite = Suite::parse(&file(values, ONE_CHECK).replace("shorten", "fix")).unwrap();
        let text = suite.render(&suite.cases[0]).unwrap();
        assert!(text.contains("Rename `a`.") && text.contains("In `/app`.") && !text.contains("{{"));
    }
}
