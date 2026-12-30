//! The tickets of the tracker: a bug, a story with its parts, and the ones that the user did not start.

use super::{DAY, HOUR, MINUTE, ago};
use crate::Demo;
use protocol::*;

const BODY: &str = "\
After the release of Monday, a search in a long page answers with one part of the page. The person who asks reads a \
text that stops in the middle of a sentence.

**How to see it**

1. Open the search and ask for `refund policy`.
2. Open the first answer.

**Expected**: the whole page, with its title.

**Seen**: the third part of the page, without its title.

```
search/page.ts: 1 part of 4 returned
```

Is the limit of 20 parts still right for the guides?

**Checklist**

- [x] See it with `refund policy`
- [ ] Read the whole page from its parts
- [ ] Test with the longest guide
";

struct Row {
    key: &'static str,
    title: &'static str,
    kind: &'static str,
    status: (&'static str, TicketStage),
    priority: &'static str,
    /// `None` when nobody has it. `you` is the user.
    assignee: Option<&'static str>,
    sprint: Option<SprintState>,
    age: i64,
}

const ROWS: [Row; 9] = [
    Row {
        key: "STORE-214",
        title: "The search returns one part of a page",
        kind: "Bug",
        status: ("In progress", TicketStage::Doing),
        priority: "High",
        assignee: Some("you"),
        sprint: Some(SprintState::Active),
        age: 2 * HOUR,
    },
    Row {
        key: "STORE-221",
        title: "Send the receipt again from the page of an order",
        kind: "Story",
        status: ("To do", TicketStage::Todo),
        priority: "Medium",
        assignee: Some("you"),
        sprint: Some(SprintState::Active),
        age: 5 * HOUR,
    },
    Row {
        key: "DOCS-37",
        title: "Say in the guide how to import a price list",
        kind: "Task",
        status: ("To do", TicketStage::Todo),
        priority: "Low",
        assignee: Some("you"),
        sprint: None,
        age: 3 * DAY,
    },
    Row {
        key: "HELP-219",
        title: "The total of the cart is wrong after a refund",
        kind: "Bug",
        status: ("To do", TicketStage::Todo),
        priority: "High",
        assignee: None,
        sprint: Some(SprintState::Active),
        age: 26 * HOUR,
    },
    Row {
        key: "STORE-223",
        title: "Show the stock of each shop on the page of a product",
        kind: "Story",
        status: ("To do", TicketStage::Todo),
        priority: "Medium",
        assignee: None,
        sprint: Some(SprintState::Next),
        age: 2 * DAY,
    },
    Row {
        key: "STORE-198",
        title: "Measure the time of a search with 100,000 pages",
        kind: "Spike",
        status: ("To do", TicketStage::Todo),
        priority: "Low",
        assignee: None,
        sprint: None,
        age: 9 * DAY,
    },
    Row {
        key: "STORE-209",
        title: "Keep the filters of a list when the user comes back",
        kind: "Story",
        status: ("In review", TicketStage::Doing),
        priority: "Medium",
        assignee: Some("robin"),
        sprint: Some(SprintState::Active),
        age: 4 * HOUR,
    },
    Row {
        key: "HELP-190",
        title: "New look for the emails of an order",
        kind: "Epic",
        status: ("In progress", TicketStage::Doing),
        priority: "Medium",
        assignee: Some("alix"),
        sprint: None,
        age: 6 * DAY,
    },
    Row {
        key: "STORE-201",
        title: "The export stops when a name has a comma",
        kind: "Bug",
        status: ("Done", TicketStage::Done),
        priority: "High",
        assignee: Some("you"),
        sprint: Some(SprintState::Active),
        age: 2 * DAY,
    },
];

pub fn person(name: &str) -> Person {
    Person { id: format!("person_{name}"), name: if name == "you" { "You".into() } else { capital(name) } }
}

fn capital(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

fn status(name: &str, stage: TicketStage) -> TicketStatus {
    TicketStatus { id: name.to_lowercase().replace(' ', "-"), name: name.into(), stage }
}

pub fn tracker() -> TrackerSettings {
    TrackerSettings {
        url: Some("https://tracker.atelier.test".into()),
        email: "you@atelier.test".into(),
        has_token: true,
        projects: ["STORE", "DOCS", "HELP"].map(String::from).into(),
        owner_field: Some("Owner".into()),
        ..TrackerSettings::default()
    }
}

pub fn fill(demo: &mut Demo) {
    for row in &ROWS {
        demo.put(Change::Ticket(Box::new(ticket(row))));
    }
}

fn ticket(row: &Row) -> Ticket {
    let is_first = row.key == "STORE-214";
    let related = |key: &str| {
        ROWS.iter().find(|row| row.key == key).map(|row| TicketRef {
            key: row.key.into(),
            title: row.title.into(),
            status: status(row.status.0, row.status.1),
        })
    };
    let link = |how: &str, key: &str| related(key).map(|ticket| TicketLink { how: how.into(), ticket });
    Ticket {
        id: format!("ticket_{}", row.key).into(),
        key: row.key.into(),
        url: format!("https://tracker.atelier.test/browse/{}", row.key),
        title: row.title.into(),
        body: if is_first { BODY.into() } else { format!("{}.\n\nThe team decided it on Monday.", row.title) },
        kind: row.kind.into(),
        status: status(row.status.0, row.status.1),
        priority: Some(row.priority.into()),
        owner: Some(person("alix")),
        assignee: row.assignee.map(person),
        reporter: Some(person("robin")),
        mine: row.assignee == Some("you"),
        labels: if is_first { vec!["search".into(), "nodes".into()] } else { Vec::new() },
        versions: if is_first { vec!["Search v2".into()] } else { Vec::new() },
        points: is_first.then(|| "3".into()),
        sprint: row.sprint.map(|state| Sprint {
            name: match state {
                SprintState::Active => "Sprint 12",
                SprintState::Next => "Sprint 13",
                SprintState::Closed => "Sprint 11",
            }
            .into(),
            state,
        }),
        due: None,
        resolution: (row.status.1 == TicketStage::Done).then(|| "Fixed".into()),
        parent: if is_first { related("HELP-190") } else { None },
        children: Vec::new(),
        links: if is_first {
            link("relates to", "STORE-198").into_iter().chain(link("is caused by", "STORE-201")).collect()
        } else {
            Vec::new()
        },
        files: if is_first {
            vec![TicketFile {
                name: "answer.png".into(),
                bytes: 184_320,
                url: "https://tracker.atelier.test/files/answer.png".into(),
            }]
        } else {
            Vec::new()
        },
        comments: if is_first { 2 } else { 0 },
        created_at: ago(row.age + 2 * DAY),
        updated_at: ago(row.age),
        later: row.key == "DOCS-37",
        pinned: is_first,
        outbox: None,
    }
}

pub fn statuses() -> Vec<TicketStatus> {
    let doing = ["In progress", "In review", "In test"].map(|name| status(name, TicketStage::Doing));
    let todo = ["To do", "Ready"].map(|name| status(name, TicketStage::Todo));
    todo.into_iter().chain(doing).chain([status("Done", TicketStage::Done)]).collect()
}

/// What the page of a ticket reads when it opens.
pub fn page(ticket: &Ticket) -> TicketPage {
    let comment = |id: &str, name: &str, body: &str, age: i64| TicketComment {
        id: id.into(),
        author: person(name),
        mine: name == "you",
        body: body.into(),
        at: ago(age),
        only_for: None,
    };
    let event = |name: &str, field: &str, from: &str, to: &str, age: i64| TicketEvent {
        author: person(name),
        at: ago(age),
        field: field.into(),
        from: from.into(),
        to: to.into(),
    };
    let comments = vec![
        comment(
            "c1",
            "robin",
            "Two people of the support saw it today. The answer looks right, so nobody doubts it.",
            DAY,
        ),
        comment("c2", "alix", "The guides are the longest pages. Please test with `returns.md`.", 3 * HOUR),
    ];
    let moves = [("To do", TicketStage::Todo), ("In progress", TicketStage::Doing), ("In review", TicketStage::Doing)]
        .into_iter()
        .map(|(name, stage)| TicketMove { id: name.to_lowercase(), to: status(name, stage), resolutions: Vec::new() });
    let done = TicketMove {
        id: "done".into(),
        to: status("Done", TicketStage::Done),
        resolutions: vec!["Fixed".into(), "Won't do".into(), "Duplicate".into()],
    };
    TicketPage {
        comments: if ticket.comments > 0 { comments } else { Vec::new() },
        events: vec![
            event("robin", "Assignee", "", "You", DAY + HOUR),
            event("you", "Status", "To do", "In progress", 2 * HOUR + 5 * MINUTE),
        ],
        moves: moves.chain([done]).filter(|to| to.to.name != ticket.status.name).collect(),
        missing: if ticket.key == "DOCS-37" { vec!["6 older comments not shown".into()] } else { Vec::new() },
    }
}

pub fn people() -> Vec<Person> {
    ["you", "alix", "robin", "sam", "noa"].map(person).into()
}
