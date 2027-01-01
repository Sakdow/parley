//! What Jira writes, and the types of the app.

use super::{
    extra::{self, Extra},
    fields::Fields,
};
use crate::{LinkedPage, adf, ticket_id};
use protocol::{
    Person, Sprint, SprintState, Ticket, TicketComment, TicketEvent, TicketFile, TicketLink, TicketMove, TicketRef,
    TicketStage, TicketStatus, Timestamp, TrackerBoard,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// The fields that each site has. [`Fields`] gives the other ones.
pub const SYSTEM: [&str; 18] = [
    "summary",
    "description",
    "issuetype",
    "status",
    "priority",
    "resolution",
    "assignee",
    "reporter",
    "labels",
    "fixVersions",
    "duedate",
    "parent",
    "subtasks",
    "issuelinks",
    "attachment",
    "comment",
    "created",
    "updated",
];

/// 0 for a date that is missing or not readable. Jira writes `+0200`, and the standard asks for `+02:00`.
pub fn date(text: &str) -> Timestamp {
    let zone = text.len().checked_sub(5).and_then(|at| text.split_at_checked(at));
    let text = match zone {
        Some((day, zone)) if zone.is_ascii() && zone.starts_with(['+', '-']) && !zone.contains(':') => {
            format!("{day}{}:{}", &zone[..3], &zone[3..])
        }
        _ => text.into(),
    };
    let parsed = OffsetDateTime::parse(&text, &Rfc3339);
    Timestamp(parsed.map_or(0, |d| (d.unix_timestamp_nanos() / 1_000_000) as i64))
}

#[derive(Deserialize)]
pub struct User {
    #[serde(rename = "accountId")]
    id: String,
    #[serde(default, rename = "displayName")]
    name: String,
    #[serde(default, rename = "accountType")]
    kind: String,
    #[serde(default = "yes")]
    active: bool,
}

fn yes() -> bool {
    true
}

impl User {
    /// An app and a closed account cannot do a ticket.
    pub fn is_someone(&self) -> bool {
        self.active && self.kind != "app"
    }
}

impl From<User> for Person {
    fn from(user: User) -> Self {
        Self { id: user.id, name: user.name }
    }
}

/// Jira gives no author for the work of a rule.
fn author(user: Option<User>) -> Person {
    user.map_or_else(|| Person { id: String::new(), name: "Automation".into() }, Person::from)
}

/// The statuses that one type of ticket can have.
#[derive(Deserialize)]
pub struct Kind {
    #[serde(default)]
    pub statuses: Vec<Status>,
}

#[derive(Deserialize)]
pub struct Status {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "statusCategory")]
    category: Option<Category>,
}

#[derive(Deserialize)]
struct Category {
    #[serde(default)]
    key: String,
}

impl From<Status> for TicketStatus {
    fn from(status: Status) -> Self {
        let stage = match status.category.as_ref().map(|c| c.key.as_str()) {
            Some("indeterminate") => TicketStage::Doing,
            Some("done") => TicketStage::Done,
            _ => TicketStage::Todo,
        };
        Self { id: status.id, name: status.name, stage }
    }
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

/// Another ticket, as a link, a parent or a child gives it.
#[derive(Deserialize)]
struct Other {
    key: String,
    #[serde(default)]
    fields: Map<String, Value>,
}

impl From<Other> for TicketRef {
    fn from(mut other: Other) -> Self {
        let title = take(&mut other.fields, "summary").unwrap_or_default();
        Self { key: other.key, title, status: status(&mut other.fields) }
    }
}

#[derive(Deserialize)]
struct Link {
    #[serde(rename = "type")]
    kind: LinkKind,
    #[serde(rename = "inwardIssue")]
    inward: Option<Other>,
    #[serde(rename = "outwardIssue")]
    outward: Option<Other>,
}

#[derive(Deserialize)]
struct LinkKind {
    #[serde(default)]
    inward: String,
    #[serde(default)]
    outward: String,
}

impl Link {
    fn into_link(self) -> Option<TicketLink> {
        let (how, other) = match (self.inward, self.outward) {
            (Some(other), _) => (self.kind.inward, other),
            (None, other) => (self.kind.outward, other?),
        };
        Some(TicketLink { how, ticket: other.into() })
    }
}

#[derive(Deserialize)]
struct File {
    #[serde(default, rename = "filename")]
    name: String,
    #[serde(default, rename = "size")]
    bytes: u64,
    #[serde(default, rename = "content")]
    url: String,
}

#[derive(Deserialize)]
pub struct OneSprint {
    id: Option<u64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    state: String,
    #[serde(rename = "startDate")]
    start: Option<String>,
    #[serde(rename = "endDate")]
    end: Option<String>,
    #[serde(rename = "completeDate")]
    closed: Option<String>,
}

impl From<OneSprint> for Sprint {
    fn from(one: OneSprint) -> Self {
        let state = match one.state.to_lowercase().as_str() {
            "active" => SprintState::Active,
            "future" => SprintState::Next,
            _ => SprintState::Closed,
        };
        let day = |text: Option<String>| text.map(|text| date(&text)).filter(|date| date.0 > 0);
        Self { id: one.id, name: one.name, state, starts: day(one.start), ends: day(one.closed.or(one.end)) }
    }
}

/// The active sprint, or the next one, or the last one that ended.
fn sprint(all: Vec<OneSprint>) -> Option<Sprint> {
    let all: Vec<Sprint> = all.into_iter().map(Sprint::from).collect();
    let first = |wanted: SprintState| all.iter().find(|sprint| sprint.state == wanted);
    let last = || all.iter().max_by_key(|sprint| sprint.ends);
    first(SprintState::Active).or_else(|| first(SprintState::Next)).or_else(last).cloned()
}

/// A page of a list of the boards.
#[derive(Deserialize)]
pub struct Values<T> {
    pub values: Vec<T>,
}

#[derive(Deserialize)]
pub struct Board {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default, rename = "type")]
    kind: String,
    location: Option<Location>,
}

#[derive(Deserialize)]
struct Location {
    #[serde(rename = "projectName")]
    project: Option<String>,
    #[serde(rename = "displayName")]
    name: Option<String>,
}

impl From<Board> for TrackerBoard {
    fn from(board: Board) -> Self {
        let place = board.location.and_then(|place| place.project.or(place.name)).unwrap_or_default();
        Self { id: board.id, name: board.name, place, has_sprints: board.kind != "kanban" }
    }
}

/// `None` also for a value of another shape, because one strange field must not hide a ticket.
fn take<T: DeserializeOwned>(fields: &mut Map<String, Value>, name: &str) -> Option<T> {
    let value = fields.remove(name).filter(|value| !value.is_null())?;
    serde_json::from_value(value).inspect_err(|error| tracing::debug!(name, %error, "a field is not readable")).ok()
}

/// The items of a list that are readable.
fn list<T: DeserializeOwned>(fields: &mut Map<String, Value>, name: &str) -> Vec<T> {
    let all: Vec<Value> = take(fields, name).unwrap_or_default();
    all.into_iter().filter_map(|item| serde_json::from_value(item).ok()).collect()
}

fn status(fields: &mut Map<String, Value>) -> TicketStatus {
    let missing = || TicketStatus { id: String::new(), name: String::new(), stage: TicketStage::Todo };
    take::<Status>(fields, "status").map_or_else(missing, TicketStatus::from)
}

/// The people of a field of one user or of several.
pub fn people(value: Value) -> Vec<Person> {
    let all = match value {
        Value::Array(all) => all,
        one => vec![one],
    };
    all.into_iter().filter_map(|one| serde_json::from_value::<User>(one).ok()).map(Person::from).collect()
}

fn estimate(value: Value) -> Option<String> {
    match value {
        // `3.0` shows as `3`.
        Value::Number(number) => Some(number.as_f64()?.to_string()),
        Value::String(text) => Some(text).filter(|t| !t.is_empty()),
        _ => None,
    }
}

#[derive(Deserialize)]
pub struct Issue {
    pub key: String,
    #[serde(default)]
    fields: Map<String, Value>,
    /// The names and the types of the fields, if the request asks for them.
    #[serde(default)]
    names: Map<String, Value>,
    #[serde(default)]
    schema: Map<String, Value>,
}

impl From<Issue> for TicketRef {
    fn from(issue: Issue) -> Self {
        Other { key: issue.key, fields: issue.fields }.into()
    }
}

impl Issue {
    /// It can have tickets that are not its sub-tasks.
    pub fn is_epic(&self) -> bool {
        self.fields.get("issuetype").and_then(|kind| kind["hierarchyLevel"].as_i64()).is_some_and(|level| level > 0)
    }

    /// The fields that [`Self::into_ticket`] leaves out.
    pub fn extra(&self, custom: &Fields) -> Extra {
        let value = |id: &String| self.fields.get(id).cloned().unwrap_or_default();
        let points = custom.points.iter().find(|id| estimate(value(id)).is_some());
        // The ticket has one owner. A field with more people shows all of them here.
        let owner = custom.owner.as_ref().map(|owner| &owner.id).filter(|id| people(value(id)).len() < 2);
        let has_place = |id: &String| {
            SYSTEM.contains(&id.as_str()) || custom.sprint.contains(id) || [points, owner].contains(&Some(id))
        };
        extra::read(self.fields.iter().filter(|(id, _)| !has_place(id)), &self.names, &self.schema)
    }

    pub fn field(mut self, name: &str) -> Value {
        self.fields.remove(name).unwrap_or_default()
    }

    pub fn into_ticket(self, base: &str, me: &str, custom: &Fields) -> Ticket {
        let mut fields = self.fields;
        let fields = &mut fields;
        let name = |named: Named| named.name;
        let assignee: Option<Person> = take::<User>(fields, "assignee").map(Person::from);
        let others = |all: Vec<Other>| all.into_iter().map(TicketRef::from).collect();
        let files = list::<File>(fields, "attachment").into_iter();
        let comments: Value = take(fields, "comment").unwrap_or_default();
        Ticket {
            id: ticket_id(base, &self.key),
            url: format!("{base}/browse/{}", self.key),
            key: self.key,
            title: take(fields, "summary").unwrap_or_default(),
            body: take::<Value>(fields, "description").map(|d| adf::to_markdown(&d)).unwrap_or_default(),
            kind: take(fields, "issuetype").map(name).unwrap_or_default(),
            status: status(fields),
            priority: take(fields, "priority").map(name),
            owner: custom.owner.as_ref().and_then(|o| people(fields.remove(&o.id)?).into_iter().next()),
            mine: assignee.as_ref().is_some_and(|person| person.id == me),
            assignee,
            reporter: take::<User>(fields, "reporter").map(Person::from),
            labels: list(fields, "labels"),
            versions: list(fields, "fixVersions").into_iter().map(name).collect(),
            points: custom.points.iter().find_map(|id| estimate(fields.remove(id)?)),
            sprint: sprint(custom.sprint.iter().flat_map(|id| list(fields, id)).collect()),
            due: take(fields, "duedate"),
            resolution: take(fields, "resolution").map(name),
            parent: take::<Other>(fields, "parent").map(TicketRef::from),
            children: others(list(fields, "subtasks")),
            links: list::<Link>(fields, "issuelinks").into_iter().filter_map(Link::into_link).collect(),
            files: files.map(|f| TicketFile { name: f.name, bytes: f.bytes, url: f.url }).collect(),
            comments: comments["total"].as_u64().unwrap_or(0) as u32,
            created_at: take::<String>(fields, "created").map(|d| date(&d)).unwrap_or_default(),
            updated_at: take::<String>(fields, "updated").map(|d| date(&d)).unwrap_or_default(),
            later: false,
            pinned: false,
            outbox: None,
        }
    }
}

#[derive(Deserialize)]
pub struct Found {
    #[serde(default)]
    pub issues: Vec<Issue>,
    #[serde(rename = "nextPageToken")]
    pub next: Option<String>,
    #[serde(default, rename = "isLast")]
    pub last: bool,
}

/// A page of the comments or of the history.
#[derive(Deserialize)]
pub struct Batch {
    #[serde(default, alias = "comments", alias = "values", alias = "worklogs")]
    pub items: Vec<Value>,
    #[serde(default)]
    pub total: usize,
}

/// A link of a ticket to a page of another application.
#[derive(Deserialize)]
pub struct Remote {
    relationship: Option<String>,
    object: RemoteObject,
}

#[derive(Deserialize)]
struct RemoteObject {
    url: String,
    title: Option<String>,
    summary: Option<String>,
}

impl From<Remote> for LinkedPage {
    fn from(remote: Remote) -> Self {
        let RemoteObject { url, title, summary } = remote.object;
        let [how, title, about] = [remote.relationship, title, summary].map(Option::unwrap_or_default);
        Self { how, title, url, about }
    }
}

#[derive(Deserialize)]
pub struct Comment {
    id: String,
    author: Option<User>,
    #[serde(default)]
    body: Value,
    #[serde(default)]
    created: String,
    visibility: Option<Visibility>,
    /// `false` for a note that the customer of a service desk does not see.
    #[serde(rename = "jsdPublic")]
    public: Option<bool>,
}

#[derive(Deserialize)]
struct Visibility {
    /// `role` or `group`.
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    value: String,
}

impl Comment {
    pub fn into_comment(self, me: &str) -> TicketComment {
        let author = author(self.author);
        let limit = self.visibility.map(|limit| format!("the {} {}", limit.kind, limit.value));
        let inside = || (self.public == Some(false)).then(|| "the team, not the customer".to_string());
        TicketComment {
            only_for: limit.or_else(inside),
            id: self.id,
            mine: author.id == me,
            author,
            body: adf::to_markdown(&self.body),
            at: date(&self.created),
        }
    }
}

/// The changes that one person made at one time.
#[derive(Deserialize)]
pub struct History {
    author: Option<User>,
    #[serde(default)]
    created: String,
    #[serde(default)]
    items: Vec<Change>,
}

#[derive(Deserialize)]
struct Change {
    #[serde(default)]
    field: String,
    from: Option<String>,
    #[serde(rename = "fromString")]
    from_text: Option<String>,
    to: Option<String>,
    #[serde(rename = "toString")]
    to_text: Option<String>,
}

impl History {
    pub fn into_events(self) -> impl Iterator<Item = TicketEvent> {
        let (author, at) = (author(self.author), date(&self.created));
        self.items.into_iter().map(move |change| TicketEvent {
            author: author.clone(),
            at,
            field: change.field,
            from: change.from_text.or(change.from).unwrap_or_default(),
            to: change.to_text.or(change.to).unwrap_or_default(),
        })
    }
}

#[derive(Deserialize)]
pub struct Transitions {
    #[serde(default)]
    pub transitions: Vec<Transition>,
}

#[derive(Deserialize)]
pub struct Transition {
    id: String,
    to: Status,
    #[serde(default)]
    fields: Map<String, Value>,
}

impl From<Transition> for TicketMove {
    fn from(mut transition: Transition) -> Self {
        let mut resolution: Map<String, Value> = take(&mut transition.fields, "resolution").unwrap_or_default();
        let resolutions = list::<Named>(&mut resolution, "allowedValues").into_iter().map(|r| r.name).collect();
        Self { id: transition.id, to: transition.to.into(), resolutions }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_date_can_have_an_offset_without_a_colon() {
        let at = Timestamp(1_783_412_430_000);
        for text in [
            "2026-07-07T10:20:30.000+0200",
            "2026-07-07T10:20:30.000+02:00",
            "2026-07-07T08:20:30Z",
            "2026-07-07T03:50:30.000-0430",
        ] {
            assert_eq!(date(text), at, "{text}");
        }
        for text in ["", "+0200", "2026-07-07", "é+é", "2026-07-07T10:20:30.000+é0", "2026-07-07T10:20:30.000+1é2"]
        {
            assert_eq!(date(text), Timestamp(0), "{text}");
        }
    }

    fn sprints(all: Value) -> Option<(String, SprintState)> {
        sprint(serde_json::from_value(all).unwrap()).map(|s| (s.name, s.state))
    }

    #[test]
    fn the_sprint_of_today_comes_before_the_next_one_and_the_last_one() {
        let one = |name: &str, state: &str, end: &str| json!({ "name": name, "state": state, "endDate": format!("2026-{end}T08:00:00.000Z") });
        let (old, last) = (one("1", "closed", "01-01"), one("2", "closed", "02-01"));
        let (now, next) = (one("3", "active", "03-01"), one("4", "future", "04-01"));
        assert_eq!(sprints(json!([last, next, now, old])), Some(("3".into(), SprintState::Active)));
        assert_eq!(sprints(json!([last, next, old])), Some(("4".into(), SprintState::Next)));
        assert_eq!(sprints(json!([last, old])), Some(("2".into(), SprintState::Closed)));
        assert_eq!(sprints(json!([])), None);
    }

    #[test]
    fn a_ticket_with_strange_fields_still_shows() {
        let issue = json!({ "key": "SHOP-1", "fields": {
            "summary": "A ticket",
            "status": "open",
            "assignee": { "name": "without an account" },
            "labels": "one",
            "issuelinks": [{ "type": {} }, 3],
            "customfield_1": ["old text of a sprint"],
            "customfield_2": 0.5,
            "customfield_3": [],
        } });
        let custom = Fields {
            sprint: vec!["customfield_1".into()],
            points: vec!["customfield_9".into(), "customfield_2".into()],
            owner: Some(super::super::fields::OwnerField { id: "customfield_3".into(), many: true }),
        };
        let ticket = serde_json::from_value::<Issue>(issue).unwrap().into_ticket("https://tracker.test", "me", &custom);
        assert_eq!((ticket.title.as_str(), ticket.points.as_deref()), ("A ticket", Some("0.5")));
        assert_eq!((ticket.sprint, ticket.owner, ticket.assignee, ticket.mine), (None, None, None, false));
        assert_eq!((ticket.status.stage, ticket.links.len()), (TicketStage::Todo, 0));
        assert_eq!(ticket.url, "https://tracker.test/browse/SHOP-1");
    }

    #[test]
    fn a_change_without_an_author_is_the_work_of_a_rule() {
        let history = json!({ "created": "2026-07-07T10:20:30.000+0200", "items": [
            { "field": "assignee", "from": null, "fromString": null, "to": "712020:wren", "toString": "Wren" },
            { "field": "Rank", "from": "1", "to": "2" },
        ] });
        let events: Vec<_> = serde_json::from_value::<History>(history).unwrap().into_events().collect();
        assert_eq!((events[0].from.as_str(), events[0].to.as_str()), ("", "Wren"));
        assert_eq!((events[1].from.as_str(), events[1].author.name.as_str()), ("1", "Automation"));
    }
}
