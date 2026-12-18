use super::check::{Verdict, is_flag};
use prompts::template::{Problem, ProblemKind};
use protocol::{PromptGroup, PromptValue};

pub fn group(group: PromptGroup) -> &'static str {
    match group {
        PromptGroup::Threads => "Fils",
        PromptGroup::Review => "Reviews",
        PromptGroup::Delivery => "Livraison",
        PromptGroup::Maintainer => "Erreurs de l’app",
        PromptGroup::Tools => "Outils de Claude",
    }
}

pub fn problem(problem: &Problem) -> String {
    let Problem { line, kind, name } = problem;
    let what = match kind {
        ProblemKind::Unknown if name.is_empty() => "il manque un nom entre {{ et }}".to_string(),
        ProblemKind::Unknown => format!("aucune valeur ne s’appelle « {name} »"),
        ProblemKind::NotClosed => format!("il manque {{{{/{name}}}}} pour fermer la section"),
        ProblemKind::NotOpen => format!("{{{{/{name}}}}} ne ferme rien"),
        ProblemKind::Unfinished => "il manque }} après {{".to_string(),
    };
    format!("Ligne {line} : {what}")
}

/// What Claude loses without the needed values.
pub fn missing(verdict: &Verdict, values: &[PromptValue]) -> Option<String> {
    let name = verdict.missing.first()?;
    let about = values.iter().find(|value| value.name == *name).map(|value| value.about.as_str()).unwrap_or_default();
    Some(format!("Il manque {{{{{name}}}}} : {}", lower(about)))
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
        assert_eq!(say(ProblemKind::Unknown, "tex"), "Ligne 3 : aucune valeur ne s’appelle « tex »");
        assert_eq!(say(ProblemKind::NotClosed, "short"), "Ligne 3 : il manque {{/short}} pour fermer la section");
        assert_eq!(say(ProblemKind::NotOpen, "short"), "Ligne 3 : {{/short}} ne ferme rien");
        assert_eq!(say(ProblemKind::Unfinished, ""), "Ligne 3 : il manque }} après {{");
    }

    #[test]
    fn a_missing_value_says_what_is_lost() {
        let verdict = Verdict { problem: None, missing: vec!["text".into()] };
        let said = missing(&verdict, &[value("text", "Ton message")]);
        assert_eq!(said.as_deref(), Some("Il manque {{text}} : ton message"));
        assert_eq!(missing(&Verdict::default(), &[]), None);
    }

    #[test]
    fn a_flag_goes_around_the_selection() {
        assert_eq!(insertion(&value("text", "Ton message"), "x"), "{{text}}");
        assert_eq!(insertion(&value("short", "Présent si court"), "x"), "{{#short}}\nx\n{{/short}}");
    }
}
