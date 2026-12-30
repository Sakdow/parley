//! What the sheet says about a plan, apart from the view.

use crate::words;
use jiff::tz::TimeZone;
use protocol::{DeliveryPlan, DeliveryRisk, PullState, RepoDelivery, RepoId, Timestamp, replica::Replica};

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
            Self::NoToken => "Add your forge token first".into(),
            Self::NotOnForge => "The remote of this repo is not on the forge".into(),
            Self::Opened(number) => format!("PR #{number} is already open"),
        }
    }
}

/// The branch goes to the forge, for a new pull request or for the open one.
pub fn leaves(repo: &RepoDelivery) -> bool {
    repo.push || repo.pull.is_some()
}

/// What stops the send, as the user reads it next to the button.
pub fn missing(plan: &DeliveryPlan) -> Option<&'static str> {
    let sends = |repo: &RepoDelivery| repo.commit.is_some() || leaves(repo) || repo.parent.is_some();
    let empty = |text: &str| text.trim().is_empty();
    if !plan.repos.iter().any(sends) {
        Some("Pick a step")
    } else if plan.repos.iter().any(|repo| repo.commit.as_deref().is_some_and(empty)) {
        Some("Write the commit message")
    } else if plan.repos.iter().any(|repo| repo.pull.as_ref().is_some_and(|pull| empty(&pull.title))) {
        Some("Write the PR title")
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
            DeliveryRisk::NotTested { .. } => repo.commit.is_some() || leaves(repo),
        }
    };
    let mut risks: Vec<_> = all.iter().filter(stays).cloned().collect();
    risks.sort_by_key(|risk| !is_secret(risk));
    risks
}

pub fn is_secret(risk: &DeliveryRisk) -> bool {
    matches!(risk, DeliveryRisk::Secret { .. })
}

/// When the tests ran. `late` if a change came after them. `None` if the app saw no test.
pub fn tests(plan: &DeliveryPlan, late: bool, now: Timestamp, zone: &TimeZone) -> Option<String> {
    let at = plan.tested?;
    let when = if words::same_day(at, now, zone) {
        format!("at {}", words::time(at, zone))
    } else {
        format!("on {}", words::date(at, zone))
    };
    Some(format!("Tests ran {when}{}", if late { ", before the last change" } else { "" }))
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
            title: "No tests since the last change".into(),
            detail: "Claude can run them before shipping".into(),
            button: "Run",
        },
        DeliveryRisk::Secret { path, line, what, .. } => {
            let what = match what.as_str() {
                "private_key" => "a private key",
                "token" => "an access token",
                "password" => "a password",
                _ => "a secret",
            };
            RiskText {
                title: format!("A line looks like {what}"),
                detail: format!("{path}, line {line}"),
                button: "View",
            }
        }
        DeliveryRisk::Conflict { repo, paths } => {
            RiskText { title: format!("Conflict with {}", base(repo)), detail: some(paths), button: "Resolve" }
        }
    }
}

/// The first names, then how many others.
fn some(paths: &[String]) -> String {
    let (shown, rest) = paths.split_at(paths.len().min(2));
    let more = if rest.is_empty() { String::new() } else { format!(" and {} more", rest.len()) };
    format!("{}{more}", shown.join(", "))
}

/// What the user asks Claude to do about a risk. A secret is for the user.
pub fn ask(risk: &DeliveryRisk, plan: &DeliveryPlan) -> Option<String> {
    match risk {
        DeliveryRisk::NotTested { .. } => {
            Some("Run the tests that cover your changes, then give me the result.".into())
        }
        DeliveryRisk::Conflict { repo, paths } => {
            let repo = plan.repos.iter().find(|known| known.repo == *repo)?;
            Some(format!(
                "{} changed the same lines as {}. Resolve the conflicts in these files, without a commit: {}.",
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
                moved: 0,
                commit: Some("fix: a".into()),
                pull: Some(pull),
                push: false,
                parent: None,
            }],
            follow: true,
            risks: Vec::new(),
            tested: None,
        }
    }

    #[test]
    fn an_empty_text_or_no_step_stops_the_send() {
        assert_eq!(missing(&plan()), None);
        let mut empty = plan();
        empty.repos[0].commit = Some("  ".into());
        assert_eq!(missing(&empty), Some("Write the commit message"));
        let mut empty = plan();
        empty.repos[0].pull.as_mut().unwrap().title.clear();
        assert_eq!(missing(&empty), Some("Write the PR title"));
        let mut empty = plan();
        (empty.repos[0].commit, empty.repos[0].pull) = (None, None);
        assert_eq!(missing(&empty), Some("Pick a step"));
        empty.repos[0].push = true;
        assert_eq!(missing(&empty), None, "the commits that are there go to the open pull request");
    }

    #[test]
    fn the_foot_says_when_the_tests_ran() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let (now, zone) = (Timestamp(20_000 * DAY + DAY / 2), TimeZone::UTC);
        let said = |tested, late| tests(&DeliveryPlan { tested, ..plan() }, late, now, &zone);
        assert_eq!(said(None, true), None);
        assert_eq!(said(Some(Timestamp(now.0 - 1000)), false).as_deref(), Some("Tests ran at 11:59"));
        let late = said(Some(Timestamp(now.0 - 3 * DAY)), true).unwrap();
        assert!(late.starts_with("Tests ran on ") && late.ends_with(", before the last change"), "{late}");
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
        assert_eq!((text.title.as_str(), text.detail.as_str()), ("Conflict with main", "a.ts, b.ts and 2 more"));
        assert!(ask(&conflict, &plan()).unwrap().contains("d.ts"));
    }

    #[test]
    fn a_secret_has_a_plain_name() {
        let secret = |what: &str| DeliveryRisk::Secret {
            repo: "repo".into(),
            path: "db.env".into(),
            line: 12,
            what: what.into(),
        };
        let text = risk(&secret("private_key"), &plan());
        assert_eq!((text.title.as_str(), text.detail.as_str()), ("A line looks like a private key", "db.env, line 12"));
        assert_eq!(risk(&secret("new kind"), &plan()).title, "A line looks like a secret");
        assert_eq!(ask(&secret("token"), &plan()), None);
    }
}
