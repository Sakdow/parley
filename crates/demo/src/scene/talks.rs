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
                    place: Some(TalkPlace {
                        path: line.path.into(),
                        side: DiffSide::New,
                        line: line.line,
                        commit: None,
                    }),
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
                "Two points to fix before merging. The rest looks good.",
            ),
            waits: false,
        },
        Entry::Line(Line {
            path: "pages/split.py",
            line: 14,
            resolved: false,
            waits: true,
            said: vec![said("sacha", 5 * 60 - 2, "Why 1,800 characters? The model counts tokens, not characters.")],
        }),
        Entry::Line(Line {
            path: "pages/store.py",
            line: 95,
            resolved: false,
            waits: false,
            said: vec![
                said("camille", 4 * 60, "The `zip` truncates silently if the two lists differ in length."),
                said("you", 3 * 60, "Good catch, adding `strict=True`."),
            ],
        }),
        Entry::Line(Line {
            path: "tests/test_split.py",
            line: 8,
            resolved: true,
            waits: false,
            said: vec![
                said("sacha", 5 * 60 - 1, "Missing a test for a page without a title."),
                said("you", 3 * 60 - 1, "Added in the last commit."),
            ],
        }),
        Entry::General {
            said: said("you", 3 * 60 - 2, "Thanks for the feedback. I’ll fix the split tonight."),
            waits: false,
        },
        Entry::General {
            said: review(
                "camille",
                2 * 60,
                Verdict::Approve,
                "Nothing to say on the search. Approved, provided the split counts tokens.",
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
                "The job has run every ten minutes on staging since yesterday. No token has expired.",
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
                "Does the job take a lock? Two instances can refresh the same token at the same time.",
            )],
        }),
    ]
}

fn search() -> Vec<Entry> {
    vec![Entry::General {
        said: review("camille", 2 * 60, Verdict::Approve, "The word search finds the right pages for me."),
        waits: false,
    }]
}
