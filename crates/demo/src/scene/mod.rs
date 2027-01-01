//! One afternoon of work: an incident on a support bot, a pull request to review, a document.
//! The names of the repositories and of the people are invented.

mod activity;
mod chat;
mod commits;
mod context;
mod crew;
mod faults;
mod limits;
mod long_talk;
mod map;
mod reviews;
mod setup;
mod talks;
mod threads;
mod tickets;
mod todos;
mod work;

use crate::{Demo, NOW};
use protocol::*;

pub use activity::activity;
pub use chat::{drafted, failed_command, live, moved, proposed_plan, queued, read_files, remote, team, trip, waits};
pub use commits::commits;
pub use context::{equipment, folder, limits, models};
pub use crew::{asks, at_work};
pub use map::map;
pub use reviews::{found, ran};
pub use setup::{first_start, setup, unset};
pub use threads::long;
pub use tickets::{boards, page as ticket_page, people, statuses, team as team_read};
pub use todos::many as many_todos;
pub use work::{Moment, at_work as on_ticket, finished, held, others};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn ago(ms: i64) -> Timestamp {
    Timestamp(NOW.0 - ms)
}

pub fn fill(demo: &mut Demo) {
    let repo = |name: &str, parent: Option<&str>| Repo {
        id: format!("repo_{name}").into(),
        name: name.into(),
        path: format!("/home/you/dev/{name}").into(),
        slug: Some(format!("atelier/{name}")),
        parent: parent.map(RepoId::from),
        root: None,
    };
    let app = Repo { slug: None, ..repo("app", None) };
    demo.put(Change::Repo(app));
    for repo in [repo("nodes", Some("repo_stack")), repo("pages", None), repo("stack", None), repo("notes", None)] {
        demo.put(Change::Repo(repo));
    }
    for (id, name, repos) in [
        ("ws_support", "Support", vec!["repo_nodes", "repo_pages", "repo_stack"]),
        ("ws_perso", "Personal", vec!["repo_notes"]),
    ] {
        let repos = repos.into_iter().map(RepoId::from).collect();
        demo.put(Change::Workspace(Workspace {
            id: id.into(),
            name: name.into(),
            repos,
            opened_at: ago(DAY),
            look: WorkspaceLook::default(),
        }));
    }
    let settings = Settings {
        roots: vec!["/home/you/dev".into()],
        forge: Forge { url: Some("https://git.atelier.test".into()), has_token: true, ..Forge::default() },
        tracker: tickets::tracker(),
        maintainer: Some(Maintainer {
            on: true,
            workspace: "ws_perso".into(),
            source: "/home/you/dev/app".into(),
            repo: Some("repo_app".into()),
            thread: Some("th_maintain".into()),
            per_hour: 6,
        }),
        ..Settings::default()
    };
    demo.put(Change::Settings(settings.into()));
    threads::fill(demo);
    reviews::fill(demo);
    talks::fill(demo);
    faults::fill(demo);
    tickets::fill(demo);
    crew::fill(demo);
    todos::fill(demo);
    change(demo, "th_bug", |thread| thread.muted = vec!["tickets".into()]);
}

fn change(demo: &mut Demo, thread: &str, change: impl FnOnce(&mut Thread)) {
    let Some(mut thread) = demo.state.threads.get(&ThreadId::from(thread)).cloned() else { return };
    change(&mut thread);
    demo.put(Change::Thread(thread));
}

/// A thread where the conversation fills almost all the context.
pub fn full_context(demo: &mut Demo) {
    change(demo, "th_bug", |thread| thread.fill = Some(ContextFill { used: 168_000, size: 200_000 }));
}

/// What Claude made in the threads.
pub fn works() -> Vec<Hit> {
    let work = |thread: &str, label: &str, url: Option<&str>| Hit::Work {
        thread: thread.into(),
        label: label.into(),
        url: url.map(String::from),
    };
    vec![
        work("th_spec", "App spec", None),
        work("th_stack", "PR #12, stack update", Some("https://git.atelier.test/atelier/stack/pulls/12")),
    ]
}

pub fn plan(thread: ThreadId) -> DeliveryPlan {
    DeliveryPlan {
        thread,
        repos: vec![RepoDelivery {
            repo: "repo_nodes".into(),
            branch: "fix/whole-page".into(),
            base: "main".into(),
            files: ["search/db.ts", "search/page.ts", "search/operations.ts"].map(String::from).into(),
            moved: 0,
            commit: Some("fix(search): build the whole page from its parts".into()),
            pull: Some(PullDraft {
                title: "fix(search): build the whole page from its parts".into(),
                body: "The node returns the whole page. It rebuilds it from its parts.".into(),
            }),
            push: false,
            parent: Some("repo_stack".into()),
        }],
        follow: true,
        risks: Vec::new(),
        tested: None,
    }
}
