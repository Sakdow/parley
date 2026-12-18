//! What the list says about a pull request, and how it reads what the user types.

use crate::words;
use protocol::{Pull, Refusal, RefusalCode, ReviewStage, Timestamp, Verdict};

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// After this time without a change, the pull request of the user is forgotten.
const QUIET: u64 = 14 * DAY;

/// `2 jours`, `3 heures`, `5 semaines`
pub fn age(now: Timestamp, at: Timestamp) -> String {
    match now.since(at).as_secs() {
        secs @ 0..HOUR => words::count((secs / 60).max(1) as usize, "minute"),
        secs @ HOUR..DAY => words::count((secs / HOUR) as usize, "heure"),
        secs => match secs / DAY {
            days @ 0..14 => words::count(days as usize, "jour"),
            days @ 14..60 => words::count((days / 7) as usize, "semaine"),
            days => words::count((days / 30) as usize, "mois"),
        },
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub text: String,
    /// The user has something to do.
    pub waits: bool,
    /// Claude works on it.
    pub runs: bool,
}

pub fn state(pull: &Pull, ready: usize, now: Timestamp) -> State {
    let waits = |text: String| State { text, waits: true, runs: false };
    let plain = |text: String| State { text, waits: false, runs: false };
    match pull.review.stage {
        ReviewStage::Ready if ready == 0 => return waits("Réponses à lire".into()),
        ReviewStage::Ready => return waits(format!("{} à relire", words::count(ready, "message"))),
        ReviewStage::Running => return State { text: "Claude la relit".into(), waits: false, runs: true },
        ReviewStage::Sent => {
            return plain(match pull.review.verdict {
                Verdict::Comment => "Commentée".into(),
                Verdict::Approve => "Approuvée".into(),
                Verdict::RequestChanges => "Changements demandés".into(),
            });
        }
        ReviewStage::New => {}
    }
    let remarks = (pull.mine && pull.remarks > 0).then(|| words::count(pull.remarks as usize, "remarque"));
    match (pull.conflict, remarks) {
        (true, Some(remarks)) => waits(format!("Conflit, {remarks}")),
        (false, Some(remarks)) => waits(remarks),
        (true, None) => State { waits: pull.mine, ..plain(format!("Conflit avec {}", pull.base.branch)) },
        (false, None) if pull.draft => plain("Brouillon".into()),
        (false, None) if pull.mine && now.since(pull.updated_at).as_secs() >= QUIET => {
            plain(format!("Sans retour depuis {}", age(now, pull.updated_at)))
        }
        (false, None) => plain(pull.labels.first().cloned().unwrap_or_default()),
    }
}

/// A pasted link of a pull request: the repository and the number.
pub fn link(text: &str) -> Option<(String, u32)> {
    let (_, rest) = text.trim().split_once("://")?;
    let rest = rest.split(['?', '#']).next()?;
    let mut parts = rest.split('/').filter(|part| !part.is_empty()).skip(1);
    let (owner, repo) = (parts.next()?, parts.next()?);
    matches!(parts.next()?, "pulls" | "pull").then_some(())?;
    Some((format!("{owner}/{repo}"), parts.next()?.parse().ok()?))
}

/// Each word is in the title, the repository, the number, the author or the branch.
pub fn matches(pull: &Pull, text: &str) -> bool {
    let about = format!("{} {} #{} {} {}", pull.title, pull.slug, pull.number, pull.author, pull.head.branch);
    let about = format!("{about} {}", pull.labels.join(" ")).to_lowercase();
    text.to_lowercase().split_whitespace().all(|word| about.contains(word))
}

/// Why a pasted link gave no pull request, and what the user can do.
pub fn bad_link(refusal: &Refusal) -> String {
    match refusal.code {
        RefusalCode::NotFound => "Gitea ne la trouve pas. Vérifie le numéro, et que ton jeton voit ce repo.".into(),
        RefusalCode::Invalid => "Ce lien ne mène pas au Gitea de tes réglages.".into(),
        RefusalCode::NotConfigured => "Ajoute l’adresse et le jeton de Gitea dans les réglages.".into(),
        RefusalCode::Offline => "Gitea ne répond pas. Réessaie dans un moment.".into(),
        _ => words::join([words::refusal(refusal).0.to_string(), refusal.detail.clone()]),
    }
}

/// A title inside a sentence. A name in capitals stays as it is.
pub fn inside(title: &str) -> String {
    let mut letters = title.chars();
    match (letters.next(), letters.next()) {
        (Some(first), second) if !second.is_some_and(char::is_uppercase) => {
            first.to_lowercase().chain(title.chars().skip(1)).collect()
        }
        _ => title.into(),
    }
}

pub fn repo_name(slug: &str) -> &str {
    slug.rsplit('/').next().unwrap_or(slug)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    const NOW: Timestamp = Timestamp(1_000_000_000_000);

    fn ago(secs: u64) -> Timestamp {
        Timestamp(NOW.0 - secs as i64 * 1000)
    }

    #[test]
    fn ages_are_short() {
        let said = [5, 3 * HOUR, 26 * HOUR, 9 * DAY, 36 * DAY, 100 * DAY].map(|secs| age(NOW, ago(secs)));
        assert_eq!(said, ["1 minute", "3 heures", "1 jour", "9 jours", "5 semaines", "3 mois"]);
    }

    #[test]
    fn the_state_says_what_waits() {
        let pull = Pull { updated_at: ago(DAY), ..fixtures::pull("p") };
        let said = |change: &dyn Fn(&mut Pull)| {
            let mut pull = pull.clone();
            change(&mut pull);
            let state = state(&pull, 2, NOW);
            (state.text, state.waits)
        };
        assert_eq!(said(&|pull| pull.review.stage = ReviewStage::Ready), ("2 messages à relire".into(), true));
        let mine = |pull: &mut Pull| (pull.mine, pull.remarks, pull.conflict) = (true, 4, true);
        assert_eq!(said(&mine), ("Conflit, 4 remarques".into(), true));
        assert_eq!(said(&|pull| (pull.mine, pull.remarks) = (false, 4)), (String::new(), false));
        let old = |pull: &mut Pull| (pull.mine, pull.updated_at) = (true, ago(22 * DAY));
        assert_eq!(said(&old), ("Sans retour depuis 3 semaines".into(), false));
    }

    #[test]
    fn reads_a_pasted_link() {
        let expected = Some(("atelier/pages".to_string(), 7));
        assert_eq!(link("https://git.atelier.test/atelier/pages/pulls/7"), expected);
        assert_eq!(link(" https://git.atelier.test/atelier/pages/pulls/7/files?w=1#line "), expected);
        assert_eq!(link("https://git.atelier.test/atelier/pages/issues/7"), None);
        assert_eq!(link("pages 7"), None);
    }

    #[test]
    fn a_title_goes_inside_a_sentence() {
        let said = ["Rien ne casse", "L’architecture suit la doc", "README à jour", ""].map(inside);
        assert_eq!(said, ["rien ne casse", "l’architecture suit la doc", "README à jour", ""]);
    }
}
