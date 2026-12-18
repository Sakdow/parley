//! What is right and what is wrong in a text, while the user writes it.

use prompts::template::{self, Problem, ProblemKind};
use protocol::PromptValue;
use std::ops::Range;

/// In the text of one repository, this value is the text of all the repositories.
pub const GENERAL: &str = "general";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    pub problem: Option<Problem>,
    /// The needed values that the text does not use.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub range: Range<usize>,
    pub name: String,
    /// `#`, `^`, `/` or `!`. `None` for a value.
    pub sign: Option<char>,
}

/// All that is between `{{` and `}}`, also in a text with a problem.
pub fn tags(text: &str) -> Vec<Tag> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(open) = text[at..].find("{{").map(|open| at + open) {
        let Some(close) = text[open..].find("}}").map(|close| open + close) else { break };
        let inside = text[open + 2..close].trim();
        let sign = inside.chars().next().filter(|first| "#^/!".contains(*first));
        let name = if sign.is_some() { inside[1..].trim() } else { inside };
        at = close + 2;
        found.push(Tag { range: open..at, name: name.into(), sign });
    }
    found
}

/// `general` is the text of all the repositories, if the text is the one of a repository.
pub fn check(text: &str, values: &[PromptValue], general: Option<&str>) -> Verdict {
    let names: Vec<&str> = values.iter().map(|value| value.name.as_str()).collect();
    let known: Vec<&str> = names.iter().copied().chain(general.map(|_| GENERAL)).collect();
    let mut used = match template::check(text, &known) {
        Ok(used) => used,
        Err(problem) => return Verdict { problem: Some(problem), missing: Vec::new() },
    };
    if let Some(general) = general.filter(|_| used.contains(&GENERAL)) {
        used.extend(template::check(general, &names).unwrap_or_default());
    }
    let missing = values.iter().filter(|value| value.needed && !used.contains(&value.name.as_str()));
    Verdict { problem: None, missing: missing.map(|value| value.name.clone()).collect() }
}

/// The text with the one of all the repositories in it, as the engine sends it.
pub fn expand(text: &str, general: &str) -> String {
    let mut whole = String::with_capacity(text.len() + general.len());
    let mut at = 0;
    for tag in tags(text).into_iter().filter(|tag| tag.name == GENERAL) {
        whole.push_str(&text[at..tag.range.start]);
        if tag.sign.is_none() {
            whole.push_str(general.trim_matches('\n'));
        }
        at = tag.range.end;
    }
    whole + &text[at..]
}

/// The bytes to show for a problem: the tag if the text has it, or the whole line.
pub fn place(text: &str, problem: &Problem) -> Range<usize> {
    let mut start = 0;
    let mut line = text;
    for (index, one) in text.split('\n').enumerate() {
        line = one;
        if index + 1 >= problem.line as usize {
            break;
        }
        start += one.len() + 1;
    }
    let whole = start..start + line.len();
    let tag = tags(text).into_iter().filter(|tag| whole.contains(&tag.range.start)).find(|tag| {
        let closes = tag.sign == Some('/');
        tag.name == problem.name && closes == (problem.kind == ProblemKind::NotOpen)
    });
    tag.map_or(whole, |tag| tag.range)
}

/// A value that the app only uses to open a section. Its content means nothing.
pub fn is_flag(value: &PromptValue) -> bool {
    value.about.starts_with("Présent si")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn values() -> Vec<PromptValue> {
        let value = |name: &str, needed| PromptValue { name: name.into(), about: String::new(), needed };
        vec![value("text", true), value("skills", false)]
    }

    #[test]
    fn a_needed_value_is_missed() {
        assert_eq!(check("{{skills}}", &values(), None).missing, ["text"]);
        assert_eq!(check("{{#skills}}{{text}}{{/skills}}", &values(), None), Verdict::default());
    }

    #[test]
    fn the_text_of_a_repository_counts_what_the_general_one_uses() {
        let general = Some("Read {{text}}");
        assert_eq!(check("{{general}}\nMore.", &values(), general), Verdict::default());
        assert_eq!(check("Alone", &values(), general).missing, ["text"]);
        let alone = check("{{general}}", &values(), None);
        assert_eq!(alone.problem.map(|problem| problem.kind), Some(ProblemKind::Unknown));
    }

    #[test]
    fn the_general_text_takes_the_place_of_its_name() {
        assert_eq!(expand("a\n{{ general }}\nb {{text}}", "\nG {{text}}\n"), "a\nG {{text}}\nb {{text}}");
        assert_eq!(expand("{{#general}}x{{/general}}", "G"), "x");
        assert_eq!(expand("nothing", "G"), "nothing");
    }

    #[test]
    fn a_problem_has_a_place() {
        let shown = |text: &str| {
            let problem = check(text, &values(), None).problem.expect("a problem");
            text[place(text, &problem)].to_string()
        };
        assert_eq!(shown("é {{text}}\nand {{tex}} {{text}}"), "{{tex}}");
        assert_eq!(shown("{{#text}}\n{{#skills}}\n{{/text}}"), "{{/text}}");
        assert_eq!(shown("a\n{{#text}} b"), "{{#text}}");
        assert_eq!(shown("a\nb {{text\n"), "b {{text");
    }

    #[test]
    fn a_flag_is_never_shown_as_a_value() {
        for original in prompts::ALL {
            for value in original.values {
                let (name, about, needed) = (value.name.to_string(), value.about.to_string(), value.needed);
                let is_shown = tags(original.text).iter().any(|tag| tag.name == name && tag.sign.is_none());
                assert!(
                    !(is_flag(&PromptValue { name, about, needed }) && is_shown),
                    "{} {}",
                    original.key,
                    value.name
                );
            }
        }
    }
}
