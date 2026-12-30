use super::check::{Verdict, is_flag};
use prompts::template::{Problem, ProblemKind};
use protocol::{PromptGroup, PromptValue};

pub fn group(group: PromptGroup) -> &'static str {
    match group {
        PromptGroup::Threads => "Threads",
        PromptGroup::Review => "Reviews",
        PromptGroup::Work => "Steps and agents",
        PromptGroup::Delivery => "Shipping",
        PromptGroup::Maintainer => "App errors",
        PromptGroup::Tools => "Claude tools",
    }
}

pub fn problem(problem: &Problem) -> String {
    let Problem { line, kind, name } = problem;
    let what = match kind {
        ProblemKind::Unknown if name.is_empty() => "missing name between {{ and }}".to_string(),
        ProblemKind::Unknown => format!("no value named “{name}”"),
        ProblemKind::NotClosed => format!("missing {{{{/{name}}}}} to close the section"),
        ProblemKind::NotOpen => format!("{{{{/{name}}}}} closes nothing"),
        ProblemKind::Unfinished => "missing }} after {{".to_string(),
    };
    format!("Line {line}: {what}")
}

/// What Claude loses without the needed values.
pub fn missing(verdict: &Verdict, values: &[PromptValue]) -> Option<String> {
    let name = verdict.missing.first()?;
    let about = values.iter().find(|value| value.name == *name).map(|value| value.about.as_str()).unwrap_or_default();
    Some(format!("Missing {{{{{name}}}}}: {}", lower(about)))
}

/// What a click on a value puts in the text.
pub fn insertion(value: &PromptValue, selected: &str) -> String {
    let name = &value.name;
    if is_flag(value) { format!("{{{{#{name}}}}}\n{selected}\n{{{{/{name}}}}}") } else { format!("{{{{{name}}}}}") }
}

fn lower(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn value(name: &str, about: &str) -> PromptValue {
        PromptValue { name: name.into(), about: about.into(), needed: true }
    }

    #[test]
    fn a_problem_says_what_to_write() {
        let say = |kind, name: &str| problem(&Problem { line: 3, kind, name: name.into() });
        assert_eq!(say(ProblemKind::Unknown, "tex"), "Line 3: no value named “tex”");
        assert_eq!(say(ProblemKind::NotClosed, "short"), "Line 3: missing {{/short}} to close the section");
        assert_eq!(say(ProblemKind::NotOpen, "short"), "Line 3: {{/short}} closes nothing");
        assert_eq!(say(ProblemKind::Unfinished, ""), "Line 3: missing }} after {{");
    }

    #[test]
    fn a_missing_value_says_what_is_lost() {
        let verdict = Verdict { problem: None, missing: vec!["text".into()] };
        let said = missing(&verdict, &[value("text", "Your message")]);
        assert_eq!(said.as_deref(), Some("Missing {{text}}: your message"));
        assert_eq!(missing(&Verdict::default(), &[]), None);
    }

    #[test]
    fn a_flag_goes_around_the_selection() {
        assert_eq!(insertion(&value("text", "Your message"), "x"), "{{text}}");
        assert_eq!(insertion(&value("short", "Present if short"), "x"), "{{#short}}\nx\n{{/short}}");
    }
}
