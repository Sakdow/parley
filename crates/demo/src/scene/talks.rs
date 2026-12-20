//! What the reviewers already wrote on the pull requests, before the user opens them.

use super::{HOUR, MINUTE, ago};
use crate::Demo;
use protocol::*;

struct Said {
    author: &'static str,
    body: &'static str,
    minutes: i64,
    verdict: Option<Verdict>,
}

const fn said(author: &'static str, minutes: i64, body: &'static str) -> Said {
    Said { author, body, minutes, verdict: None }
}

const fn review(author: &'static str, minutes: i64, verdict: Verdict, body: &'static str) -> Said {
    Said { author, body, minutes, verdict: Some(verdict) }
}

struct Line {
    path: &'static str,
    line: u32,
    resolved: bool,
    waits: bool,
    said: Vec<Said>,
}

/// A general remark of the conversation, or a discussion on one line of the diff.
enum Entry {
    General { said: Said, waits: bool },
    Line(Line),
}

pub fn fill(demo: &mut Demo) {
    for (pull, entries) in [("pr_4", mine()), ("pr_31", hotfix()), ("pr_7", search())] {
        let url = demo.state.pulls.get(&PullId::from(pull)).map(|pull| pull.url.clone()).unwrap_or_default();
        let mut id = 9_000;
        let mut remark = |said: &Said| {
            id += 1;
            Remark {
                id,
                author: said.author.into(),
                body: said.body.into(),
                at: ago(said.minutes * MINUTE),
                url: format!("{url}#issuecomment-{id}"),
                verdict: said.verdict,
                mine: said.author == "you",
            }
        };
        let talks = entries
            .into_iter()
            .map(|entry| match entry {
                Entry::General { said, waits } => {
                    Talk { place: None, remarks: vec![remark(&said)], resolved: false, waits }
                }
                Entry::Line(line) => Talk {
                    place: Some(TalkPlace { path: line.path.into(), side: DiffSide::New, line: line.line }),
                    remarks: line.said.iter().map(&mut remark).collect(),
                    resolved: line.resolved,
                    waits: line.waits,
                },
            })
            .collect();
        demo.talks.insert(pull.into(), talks);
    }
}

/// The pull request of the user: two reviewers wrote, and two of their texts wait for an answer.
fn mine() -> Vec<Entry> {
    vec![
        Entry::General {
            said: review(
                "sacha",
                5 * 60,
                Verdict::RequestChanges,
                "Deux points à revoir avant de fusionner. Le reste me va.",
            ),
            waits: false,
        },
        Entry::Line(Line {
            path: "pages/split.py",
            line: 14,
            resolved: false,
            waits: true,
            said: vec![said(
                "sacha",
                5 * 60 - 2,
                "Pourquoi 1 800 caractères ? Le modèle compte en tokens, pas en caractères.",
            )],
        }),
        Entry::Line(Line {
            path: "pages/store.py",
            line: 95,
            resolved: false,
            waits: false,
            said: vec![
                said("camille", 4 * 60, "Le `zip` coupe en silence si les deux listes n’ont pas la même taille."),
                said("you", 3 * 60, "Bien vu, j’ajoute `strict=True`."),
            ],
        }),
        Entry::Line(Line {
            path: "tests/test_split.py",
            line: 8,
            resolved: true,
            waits: false,
            said: vec![
                said("sacha", 5 * 60 - 1, "Il manque un test sur une page sans titre."),
                said("you", 3 * 60 - 1, "Ajouté dans le dernier commit."),
            ],
        }),
        Entry::General {
            said: said("you", 3 * 60 - 2, "Merci pour les retours. Je corrige le découpage ce soir."),
            waits: false,
        },
        Entry::General {
            said: review(
                "camille",
                2 * 60,
                Verdict::Approve,
                "Rien à redire sur la recherche. J’approuve, à condition que le découpage compte en tokens.",
            ),
            waits: true,
        },
    ]
}

fn hotfix() -> Vec<Entry> {
    vec![
        Entry::General {
            said: said(
                "robin",
                2 * 60,
                "Le job tourne toutes les dix minutes en recette depuis hier. Aucun jeton n’a expiré.",
            ),
            waits: false,
        },
        Entry::Line(Line {
            path: "pages/query.py",
            line: 53,
            resolved: false,
            waits: false,
            said: vec![said(
                "camille",
                HOUR / MINUTE,
                "Le job prend un verrou ? Deux instances peuvent rafraîchir le même jeton en même temps.",
            )],
        }),
    ]
}

fn search() -> Vec<Entry> {
    vec![Entry::General {
        said: review("camille", 2 * 60, Verdict::Approve, "La recherche par mots trouve les bonnes pages chez moi."),
        waits: false,
    }]
}
