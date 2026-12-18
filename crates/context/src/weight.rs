//! What fills the context, in tokens.

use crate::skills::{KnownSkill, MAX_LISTED};
use protocol::{Rule, RuleReach, Skill, Weight};

/// A mix of English and French Markdown gives from 3 to 4 bytes for each token. The result is an estimate.
pub const BYTES_PER_TOKEN: f32 = 3.5;

/// The labels that the window shows. The label of the rules of a repository is this text and the name.
pub const PERSONAL_RULES: &str = "Règles personnelles";
pub const REPO_RULES: &str = "Règles de ";
pub const SKILL_LIST: &str = "Liste des skills";
pub const USED_SKILLS: &str = "Skills utilisés";

pub fn tokens(bytes: u64) -> u32 {
    (bytes as f32 / BYTES_PER_TOKEN).ceil() as u32
}

/// The bytes of the list of skills that Claude reads at the start of a session.
pub(crate) fn listed<'a>(known: impl Iterator<Item = &'a KnownSkill>) -> u64 {
    let size = |known: &KnownSkill| {
        let text: usize = known.skill.text.chars().take(MAX_LISTED).map(char::len_utf8).sum();
        (known.skill.name.len() + text + "- : \n".len()) as u64
    };
    known.filter(|known| known.listed).map(size).sum()
}

/// Totals by layer, from the heaviest. Only what is loaded counts.
pub(crate) fn totals(rules: &[Rule], skills: &[Skill], list: u64) -> Vec<Weight> {
    let mut sums: Vec<(String, u64)> = Vec::new();
    let mut add = |label: String, bytes: u64| match sums.iter_mut().find(|(known, _)| *known == label) {
        Some((_, sum)) => *sum += bytes,
        None => sums.push((label, bytes)),
    };
    for rule in rules.iter().filter(|rule| rule.loaded) {
        let label = match &rule.scope {
            RuleReach::Repo { name: repo } | RuleReach::Paths { repo, .. } if !repo.is_empty() => {
                format!("{REPO_RULES}{repo}")
            }
            _ => PERSONAL_RULES.to_string(),
        };
        add(label, rule.bytes.into());
    }
    add(SKILL_LIST.into(), list);
    for skill in skills.iter().filter(|skill| skill.used > 0) {
        add(USED_SKILLS.into(), skill.bytes.into());
    }
    let mut out: Vec<Weight> = sums
        .into_iter()
        .filter(|(_, bytes)| *bytes > 0)
        .map(|(label, bytes)| Weight { label, tokens: tokens(bytes) })
        .collect();
    out.sort_by_key(|weight| std::cmp::Reverse(weight.tokens));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_up() {
        assert_eq!((tokens(0), tokens(1), tokens(7), tokens(3500)), (0, 1, 2, 1000));
    }

    #[test]
    fn one_total_for_each_layer_from_the_heaviest() {
        let rule = |scope, bytes, loaded| Rule {
            path: String::new(),
            title: String::new(),
            scope,
            bytes,
            loaded,
            cause: None,
        };
        let shop = || RuleReach::Repo { name: "shop".into() };
        let rules = [
            rule(RuleReach::Everywhere, 350, true),
            rule(shop(), 700, true),
            rule(RuleReach::Paths { repo: "shop".into(), globs: vec![] }, 700, true),
            rule(RuleReach::Paths { repo: String::new(), globs: vec![] }, 350, true),
            rule(shop(), 9_999, false),
        ];
        let totals = totals(&rules, &[], 0);
        let shown: Vec<(&str, u32)> = totals.iter().map(|w| (w.label.as_str(), w.tokens)).collect();
        assert_eq!(shown, [("Règles de shop", 400), ("Règles personnelles", 200)]);
    }
}
