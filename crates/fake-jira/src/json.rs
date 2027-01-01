//! What the server writes, in the shape of the REST API v3.

use crate::{
    BoardSpec, SprintSpec,
    server::{account, email},
    state::{Change, Comment, State, Ticket},
    workflow::{Move, RESOLUTIONS, Status},
};
use serde_json::{Map, Value, json};
use time::{Duration, OffsetDateTime, UtcOffset};

/// The ids of the custom fields.
pub const SPRINT: &str = "customfield_10020";
pub const POINTS: &str = "customfield_10016";
pub const OWNER: &str = "customfield_10050";

const RANK: &str = "customfield_10019";
const DEVELOPMENT: &str = "customfield_10000";
/// The id of the first field of [`crate::TicketSpec::field`].
const FIRST_FIELD: usize = 10_100;

const TYPES: &str = "com.atlassian.jira.plugin.system.customfieldtypes";

/// The number of comments that a ticket holds in a search. The page of the ticket gives all of them.
const SHORT: usize = 20;

pub fn date(millis: i64) -> String {
    let at = OffsetDateTime::from_unix_timestamp_nanos(i128::from(millis) * 1_000_000)
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
        .to_offset(UtcOffset::from_hms(2, 0, 0).unwrap_or(UtcOffset::UTC));
    let (day, clock) = (at.date(), at.time());
    format!("{day}T{:02}:{:02}:{:02}.{:03}+0200", clock.hour(), clock.minute(), clock.second(), clock.millisecond())
}

pub fn person(state: &State, name: &str) -> Value {
    let id = account(name);
    json!({
        "self": format!("{}/rest/api/3/user?accountId={id}", state.base_url),
        "accountId": id,
        "accountType": "atlassian",
        "emailAddress": email(name),
        "displayName": name,
        "active": true,
        "timeZone": "Europe/Paris",
    })
}

pub fn status(status: &Status) -> Value {
    let (id, name) = match status.category {
        "new" => (2, "To Do"),
        "done" => (3, "Done"),
        _ => (4, "In Progress"),
    };
    json!({
        "id": status.id,
        "name": status.name,
        "statusCategory": { "id": id, "key": status.category, "name": name },
    })
}

/// `known` is a person with a token. A stranger sees the fields of the system only.
pub fn fields(state: &State, known: bool) -> Value {
    let field = |id: &str, name: &str, schema: Value| json!({ "id": id, "key": id, "name": name, "custom": id.starts_with("custom"), "schema": schema });
    let custom = |kind: &str, custom: &str| json!({ "type": kind, "custom": custom });
    let list = |items: &str, custom: &str| json!({ "type": "array", "items": items, "custom": custom });
    let mut all = vec![
        field("summary", "Summary", json!({ "type": "string", "system": "summary" })),
        field("assignee", "Assignee", json!({ "type": "user", "system": "assignee" })),
        json!({ "id": "issuekey", "key": "issuekey", "name": "Key", "custom": false }),
    ];
    if known {
        let owner = if state.many_owners {
            list("user", &format!("{TYPES}:multiuserpicker"))
        } else {
            custom("user", &format!("{TYPES}:userpicker"))
        };
        all.extend([
            field(SPRINT, "Sprint", list("json", "com.pyxis.greenhopper.jira:gh-sprint")),
            field(POINTS, "Story point estimate", custom("number", "com.pyxis.greenhopper.jira:jsw-story-points")),
            field(OWNER, "Owner", owner),
            field("customfield_10060", "Team name", custom("string", &format!("{TYPES}:textfield"))),
            field(RANK, "Rank", custom("any", "com.pyxis.greenhopper.jira:gh-lexo-rank")),
            field(
                DEVELOPMENT,
                "Development",
                custom("any", "com.atlassian.jira.plugins.jira-development-integration-plugin:devsummarycf"),
            ),
        ]);
        all.extend(state.fields.iter().enumerate().map(|(index, (name, kind))| {
            let kind = if kind.contains(':') { kind.clone() } else { format!("{TYPES}:{kind}") };
            field(&field_id(index), name, custom("any", &kind))
        }));
    }
    Value::Array(all)
}

fn field_id(index: usize) -> String {
    format!("customfield_{}", FIRST_FIELD + index)
}

/// The `names` or the `schema` of the fields of a ticket.
pub fn about_fields(state: &State, of_ticket: &Value, part: &str) -> Value {
    let known = fields(state, true);
    let one = |id: &String| {
        let known = known.as_array().into_iter().flatten().find(|field| field["id"] == *id);
        let value = match (known, part) {
            (Some(field), "names") => field["name"].clone(),
            (Some(field), _) => field["schema"].clone(),
            (None, "names") => match id.as_str() {
                "versions" => "Affects versions".into(),
                "timetracking" => "Time tracking".into(),
                "worklog" => "Log Work".into(),
                "fixVersions" => "Fix versions".into(),
                _ => format!("{}{}", id[..1].to_uppercase(), &id[1..]).into(),
            },
            (None, _) => json!({ "type": "any", "system": id }),
        };
        (id.clone(), value)
    };
    of_ticket.as_object().into_iter().flat_map(Map::keys).map(one).collect::<Map<_, _>>().into()
}

pub fn pages(ticket: &Ticket) -> Value {
    let page = |(index, (how, title, url)): (usize, &(String, String, String))| {
        json!({
            "id": 10_000 + index,
            "relationship": how,
            "application": { "type": "com.atlassian.confluence", "name": "Confluence" },
            "object": { "url": url, "title": title, "icon": {}, "status": { "icon": {} } },
        })
    };
    ticket.spec.pages.iter().enumerate().map(page).collect()
}

fn kind(ticket: &Ticket) -> Value {
    let name = ticket.spec.kind.as_str();
    let level = match name {
        "Epic" => 1,
        "Sub-task" => -1,
        _ => 0,
    };
    json!({ "name": name, "subtask": level < 0, "hierarchyLevel": level })
}

pub fn board(state: &State, index: usize, spec: &BoardSpec) -> Value {
    json!({
        "id": index + 1,
        "self": format!("{}/rest/agile/1.0/board/{}", state.base_url, index + 1),
        "name": spec.name,
        "type": spec.kind,
        "location": { "projectId": 1, "projectKey": "SHOP", "projectName": "Shop", "displayName": "Shop (SHOP)" },
    })
}

/// The sprints of a board in one of the states.
pub fn sprints(state: &State, board: &BoardSpec, states: &[&str]) -> Vec<Value> {
    let all = state.sprints.iter().enumerate();
    all.filter(|(_, spec)| board.sprints.contains(&spec.name) && states.contains(&spec.state))
        .map(|(index, spec)| sprint(state, index, spec))
        .collect()
}

fn sprint(state: &State, index: usize, spec: &SprintSpec) -> Value {
    let now = OffsetDateTime::now_utc();
    let day = |from_now: i64| format!("{}T08:00:00.000Z", (now + Duration::days(from_now)).date());
    let mut out = json!({
        "self": format!("{}/rest/agile/1.0/sprint/{}", state.base_url, index + 1),
        "id": index + 1,
        "name": spec.name,
        "state": spec.state,
        "boardId": 1,
        "goal": "",
        "startDate": day(spec.ends - 14),
        "endDate": day(spec.ends),
    });
    if spec.state == "closed" {
        out["completeDate"] = day(spec.ends).into();
    }
    out
}

fn short(state: &State, ticket: &Ticket) -> Value {
    json!({
        "id": ticket.id.to_string(),
        "key": ticket.spec.key,
        "self": format!("{}/rest/api/3/issue/{}", state.base_url, ticket.id),
        "fields": {
            "summary": ticket.spec.title,
            "status": status(ticket.status),
            "issuetype": kind(ticket),
        },
    })
}

fn links(state: &State, ticket: &Ticket) -> Value {
    let find = |key: &String| state.tickets.iter().find(|t| t.spec.key == *key);
    let kind = json!({ "id": "10000", "name": "Blocks", "inward": "is blocked by", "outward": "blocks" });
    let blocked = ticket.spec.blocks.iter().filter_map(find).map(|other| ("outwardIssue", other));
    let blockers = state.tickets.iter().filter(|other| other.spec.blocks.contains(&ticket.spec.key));
    let all = blocked.chain(blockers.map(|other| ("inwardIssue", other)));
    all.map(|(side, other)| json!({ "id": other.id.to_string(), "type": kind, side: short(state, other) })).collect()
}

pub fn comment(state: &State, comment: &Comment) -> Value {
    let mut out = json!({
        "id": comment.id.to_string(),
        "author": person(state, &comment.author),
        "updateAuthor": person(state, &comment.author),
        "body": comment.body,
        "created": date(comment.at),
        "updated": date(comment.at),
        "jsdPublic": true,
    });
    for (name, value) in comment.more.as_object().into_iter().flatten() {
        out[name] = value.clone();
    }
    out
}

pub fn change(state: &State, change: &Change) -> Value {
    let text = |text: &str| if text.is_empty() { Value::Null } else { text.into() };
    let mut out = json!({
        "id": change.id.to_string(),
        "created": date(change.at),
        "items": [{
            "field": change.field,
            "fieldtype": "jira",
            "fieldId": change.field.to_lowercase(),
            "from": null,
            "fromString": text(&change.from),
            "to": null,
            "toString": text(&change.to),
        }],
    });
    if !change.author.is_empty() {
        out["author"] = person(state, &change.author);
    }
    out
}

/// The ticket with the fields that the request names, and without the other ones.
pub fn ticket(state: &State, ticket: &Ticket, wanted: &[&str]) -> Value {
    let spec = &ticket.spec;
    let who = |name: &Option<String>| name.as_ref().map_or(Value::Null, |name| person(state, name));
    let owners: Vec<Value> = spec.owners.iter().map(|name| person(state, name)).collect();
    let owner = match owners.first() {
        None => Value::Null,
        Some(_) if state.many_owners => Value::Array(owners),
        Some(first) => first.clone(),
    };
    let sprints = state.sprints.iter().enumerate().filter(|(_, s)| spec.sprints.contains(&s.name));
    let sprints: Vec<Value> = sprints.map(|(index, s)| sprint(state, index, s)).collect();
    let is_child = |t: &&Ticket| t.spec.parent.as_ref() == Some(&spec.key) && t.spec.kind == "Sub-task";
    let children: Value = state.tickets.iter().filter(is_child).map(|child| short(state, child)).collect();
    let files = spec.files.iter().enumerate().map(|(index, (name, bytes))| {
        let id = ticket.id * 100 + index as u64;
        let content = format!("{}/rest/api/3/attachment/content/{id}", state.base_url);
        json!({ "id": id.to_string(), "filename": name, "size": bytes, "content": content })
    });
    let said: Vec<Value> = ticket.comments.iter().take(SHORT).map(|c| comment(state, c)).collect();
    let named = |names: &[String]| names.iter().map(|name| json!({ "name": name })).collect::<Value>();

    let mut fields = Map::new();
    for (name, value) in [
        ("summary", json!(spec.title)),
        ("description", spec.body.clone()),
        ("issuetype", kind(ticket)),
        ("project", json!({ "key": ticket.project() })),
        ("status", status(ticket.status)),
        ("priority", json!({ "name": spec.priority })),
        ("resolution", ticket.resolution.as_ref().map_or(Value::Null, |name| json!({ "name": name }))),
        ("assignee", who(&spec.assignee)),
        ("reporter", who(&spec.reporter)),
        ("labels", json!(spec.labels)),
        ("fixVersions", named(&spec.versions)),
        ("duedate", json!(spec.due)),
        ("subtasks", children),
        ("issuelinks", links(state, ticket)),
        ("attachment", files.collect()),
        ("comment", json!({ "comments": said, "startAt": 0, "maxResults": SHORT, "total": ticket.comments.len() })),
        ("created", json!(date(ticket.created))),
        ("updated", json!(date(ticket.updated))),
        (SPRINT, if sprints.is_empty() { Value::Null } else { Value::Array(sprints) }),
        (POINTS, json!(spec.points)),
        (OWNER, owner),
        ("environment", spec.environment.clone()),
        ("timetracking", spec.spent.clone()),
        ("worklog", spec.log.clone()),
        ("components", named(&spec.components)),
        ("versions", named(&spec.affects)),
        ("security", Value::Null),
        ("creator", who(&spec.reporter)),
        ("votes", json!({ "votes": 0, "hasVoted": false })),
        ("watches", json!({ "watchCount": spec.watchers.len(), "isWatching": false })),
        ("workratio", json!(-1)),
        ("aggregateprogress", json!({ "progress": 0, "total": 0 })),
        (RANK, json!("0|i0003z:")),
        (DEVELOPMENT, json!("{}")),
    ] {
        fields.insert(name.into(), value);
    }
    for (index, (name, _)) in state.fields.iter().enumerate() {
        let own = spec.fields.iter().find(|(known, _, _)| known == name).map(|(_, _, value)| value.clone());
        fields.insert(field_id(index), own.unwrap_or_default());
    }
    // A ticket without a parent does not have this field at all.
    if let Some(parent) = spec.parent.as_ref().and_then(|key| state.tickets.iter().find(|t| t.spec.key == *key)) {
        fields.insert("parent".into(), short(state, parent));
    }
    if !wanted.contains(&"*all") {
        fields.retain(|name, _| wanted.contains(&name.as_str()));
    }
    json!({
        "id": ticket.id.to_string(),
        "key": spec.key,
        "self": format!("{}/rest/api/3/issue/{}", state.base_url, ticket.id),
        "fields": fields,
    })
}

pub fn transition(one: &Move, with_fields: bool) -> Value {
    let mut out = json!({
        "id": one.id,
        "name": one.name,
        "to": status(one.to),
        "hasScreen": one.asks,
        "isAvailable": true,
    });
    if with_fields {
        let values: Vec<Value> = RESOLUTIONS.iter().map(|name| json!({ "name": name })).collect();
        let resolution =
            json!({ "required": true, "name": "Resolution", "key": "resolution", "allowedValues": values });
        out["fields"] = if one.asks { json!({ "resolution": resolution }) } else { json!({}) };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_has_an_offset_without_a_colon() {
        assert_eq!(date(1_783_412_430_005), "2026-07-07T10:20:30.005+0200");
    }
}
