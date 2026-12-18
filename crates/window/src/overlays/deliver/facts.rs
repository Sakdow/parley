//! What the sheet says about a plan, apart from the view.

use crate::words;
use protocol::{DeliveryPlan, DeliveryRisk, PullState, RepoDelivery, RepoId, replica::Replica};

/// Why the plan has no pull request for a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoPull {
    NoToken,
    NotOnForge,
    Opened(u32),
}

impl NoPull {
    pub fn read(plan: &RepoDelivery, replica: &Replica) -> Self {
        let slug = replica.repos.get(&plan.repo).and_then(|repo| repo.slug.as_deref());
        let opened = replica.pulls.values().find(|pull| {
            pull.state == PullState::Open && pull.head.branch == plan.branch && Some(pull.slug.as_str()) == slug
        });
        match opened {
            Some(pull) => Self::Opened(pull.number),
            None if !replica.settings.forge.has_token => Self::NoToken,
            None => Self::NotOnForge,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Self::NoToken => "Ajoute d’abord le jeton de ta forge".into(),
            Self::NotOnForge => "Le remote de ce repo n’est pas sur la forge".into(),
            Self::Opened(number) => format!("La PR #{number} est déjà ouverte, fais le push dans le terminal"),
        }
    }
}

/// What stops the send, as the user reads it next to the button.
pub fn missing(plan: &DeliveryPlan) -> Option<&'static str> {
    let sends = |repo: &RepoDelivery| repo.commit.is_some() || repo.pull.is_some() || repo.parent.is_some();
    let empty = |text: &str| text.trim().is_empty();
    if !plan.repos.iter().any(sends) {
        Some("Choisis une étape")
    } else if plan.repos.iter().any(|repo| repo.commit.as_deref().is_some_and(empty)) {
        Some("Écris le message du commit")
    } else if plan.repos.iter().any(|repo| repo.pull.as_ref().is_some_and(|pull| empty(&pull.title))) {
        Some("Écris le titre de la PR")
    } else {
        None
    }
}

/// The risks of the steps that stay, the secrets first. A secret leaves only with a commit, a conflict stops only a
/// pull request.
pub fn risks(all: &[DeliveryRisk], plan: &DeliveryPlan) -> Vec<DeliveryRisk> {
    let stays = |risk: &&DeliveryRisk| {
        let Some(repo) = plan.repos.iter().find(|repo| repo.repo == *risk.repo()) else { return false };
        match risk {
            DeliveryRisk::Secret { .. } => repo.commit.is_some(),
            DeliveryRisk::Conflict { .. } => repo.pull.is_some(),
            DeliveryRisk::NotTested { .. } => repo.commit.is_some() || repo.pull.is_some(),
        }
    };
    let mut risks: Vec<_> = all.iter().filter(stays).cloned().collect();
    risks.sort_by_key(|risk| !is_secret(risk));
    risks
}

pub fn is_secret(risk: &DeliveryRisk) -> bool {
    matches!(risk, DeliveryRisk::Secret { .. })
}

pub struct RiskText {
    pub title: String,
    pub detail: String,
    pub button: &'static str,
}

pub fn risk(risk: &DeliveryRisk, plan: &DeliveryPlan) -> RiskText {
    let base = |id: &RepoId| plan.repos.iter().find(|repo| repo.repo == *id).map_or("", |repo| repo.base.as_str());
    match risk {
        DeliveryRisk::NotTested { .. } => RiskText {
            title: "Aucun test depuis la dernière modification".into(),
            detail: "Claude peut les lancer avant l’envoi".into(),
            button: "Lancer",
        },
        DeliveryRisk::Secret { path, line, what, .. } => {
            let what = match what.as_str() {
                "private_key" => "une clé privée",
                "token" => "un jeton d’accès",
                "password" => "un mot de passe",
                _ => "un secret",
            };
            RiskText {
                title: format!("Une ligne ressemble à {what}"),
                detail: format!("{path}, ligne {line}"),
                button: "Voir",
            }
        }
        DeliveryRisk::Conflict { repo, paths } => {
            RiskText { title: format!("Conflit avec {}", base(repo)), detail: some(paths), button: "Résoudre" }
        }
    }
}

/// The first names, then how many others.
fn some(paths: &[String]) -> String {
    let (shown, rest) = paths.split_at(paths.len().min(2));
    let more = if rest.is_empty() { String::new() } else { format!(" et {}", words::count(rest.len(), "autre")) };
    format!("{}{more}", shown.join(", "))
}

/// What the user asks Claude to do about a risk. A secret is for the user.
pub fn ask(risk: &DeliveryRisk, plan: &DeliveryPlan) -> Option<String> {
    match risk {
        DeliveryRisk::NotTested { .. } => {
            Some("Lance les tests qui couvrent tes modifications, puis donne-moi le résultat.".into())
        }
        DeliveryRisk::Conflict { repo, paths } => {
            let repo = plan.repos.iter().find(|known| known.repo == *repo)?;
            Some(format!(
                "{} a changé les mêmes lignes que {}. Résous les conflits dans ces fichiers, sans commit : {}.",
                repo.base,
                repo.branch,
                paths.join(", ")
            ))
        }
        DeliveryRisk::Secret { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::PullDraft;

    fn plan() -> DeliveryPlan {
        let pull = PullDraft { title: "fix: a".into(), body: String::new() };
        DeliveryPlan {
            thread: "th".into(),
            repos: vec![RepoDelivery {
                repo: "repo".into(),
                branch: "fix/a".into(),
                base: "main".into(),
                files: vec!["a.ts".into()],
                commit: Some("fix: a".into()),
                pull: Some(pull),
                push: false,
                parent: None,
            }],
            follow: true,
            risks: Vec::new(),
        }
    }

    #[test]
    fn an_empty_text_or_no_step_stops_the_send() {
        assert_eq!(missing(&plan()), None);
        let mut empty = plan();
        empty.repos[0].commit = Some("  ".into());
        assert_eq!(missing(&empty), Some("Écris le message du commit"));
        let mut empty = plan();
        empty.repos[0].pull.as_mut().unwrap().title.clear();
        assert_eq!(missing(&empty), Some("Écris le titre de la PR"));
        let mut empty = plan();
        (empty.repos[0].commit, empty.repos[0].pull) = (None, None);
        assert_eq!(missing(&empty), Some("Choisis une étape"));
    }

    #[test]
    fn a_risk_goes_away_with_its_step() {
        let repo = RepoId::from("repo");
        let secret = DeliveryRisk::Secret { repo: repo.clone(), path: ".env".into(), line: 2, what: "token".into() };
        let conflict = DeliveryRisk::Conflict { repo: repo.clone(), paths: vec!["a.ts".into()] };
        let all = [secret.clone(), conflict.clone(), DeliveryRisk::NotTested { repo }];
        assert_eq!(risks(&all, &plan()).len(), 3);
        let late = [conflict.clone(), secret.clone()];
        assert_eq!(risks(&late, &plan()), [secret.clone(), conflict.clone()], "the worst comes first");
        let mut no_commit = plan();
        no_commit.repos[0].commit = None;
        assert!(!risks(&all, &no_commit).contains(&secret));
        let mut no_pull = plan();
        no_pull.repos[0].pull = None;
        assert!(!risks(&all, &no_pull).contains(&conflict));
    }

    #[test]
    fn a_long_conflict_says_how_many_files_are_left() {
        let paths: Vec<String> = ["a.ts", "b.ts", "c.ts", "d.ts"].map(String::from).into();
        let conflict = DeliveryRisk::Conflict { repo: "repo".into(), paths };
        let text = risk(&conflict, &plan());
        assert_eq!((text.title.as_str(), text.detail.as_str()), ("Conflit avec main", "a.ts, b.ts et 2 autres"));
        assert!(ask(&conflict, &plan()).unwrap().contains("d.ts"));
    }

    #[test]
    fn a_secret_has_a_name_in_french() {
        let secret = |what: &str| DeliveryRisk::Secret {
            repo: "repo".into(),
            path: "db.env".into(),
            line: 12,
            what: what.into(),
        };
        let text = risk(&secret("private_key"), &plan());
        assert_eq!(
            (text.title.as_str(), text.detail.as_str()),
            ("Une ligne ressemble à une clé privée", "db.env, ligne 12")
        );
        assert_eq!(risk(&secret("new kind"), &plan()).title, "Une ligne ressemble à un secret");
        assert_eq!(ask(&secret("token"), &plan()), None);
    }
}
