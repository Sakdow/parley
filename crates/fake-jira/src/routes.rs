use crate::{
    document,
    jql::{self, Now},
    json::{self, OWNER},
    query::Query,
    server::account,
    state::{Refused, State, Ticket, on_field, refused},
    workflow,
};
use serde_json::{Value, json as object};

#[derive(Debug)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Payload,
}

#[derive(Debug)]
pub enum Payload {
    Json(Value),
    Html(String),
    File(Vec<u8>),
    Empty,
}

impl Reply {
    pub fn json(status: u16, value: Value) -> Self {
        Self { status, headers: Vec::new(), body: Payload::Json(value) }
    }

    pub fn error(status: u16, message: &str) -> Self {
        Self::json(status, object!({ "errorMessages": [message], "errors": {} }))
    }

    fn done() -> Self {
        Self { status: 204, headers: Vec::new(), body: Payload::Empty }
    }
}

/// A request to the API. `path` has the parts after `/rest/api/3/`, or `agile` and the parts after `/rest/agile/1.0/`.
pub struct Call<'a> {
    /// The name of the person. Empty for a stranger, because Jira lets a wrong token in as a stranger.
    pub by: &'a str,
    pub method: &'a str,
    pub path: &'a [String],
    pub query: &'a Query,
    pub body: &'a Value,
}

impl Call<'_> {
    /// A search is a `POST` that changes nothing.
    pub fn writes(&self) -> bool {
        self.method != "GET" && self.path.first().is_none_or(|p| p != "search")
    }
}

pub fn answer(state: &mut State, call: &Call) -> Reply {
    route(state, call).unwrap_or_else(|error| {
        let errors: Value =
            error.field.into_iter().collect::<Vec<_>>().into_iter().fold(object!({}), |mut all, one| {
                all[one.0] = one.1.into();
                all
            });
        let messages: Vec<String> = error.message.into_iter().collect();
        Reply::json(error.status, object!({ "errorMessages": messages, "errors": errors }))
    })
}

fn route(state: &mut State, call: &Call) -> Result<Reply, Refused> {
    let path: Vec<&str> = call.path.iter().map(String::as_str).collect();
    let stranger = call.by.is_empty();
    match (call.method, path.as_slice()) {
        ("GET", ["myself"]) if stranger => Err(refused(401, "Client must be authenticated to access this resource.")),
        ("GET", ["myself"]) => Ok(Reply::json(200, json::person(state, call.by))),
        ("GET", ["field"]) => Ok(Reply::json(200, json::fields(state, !stranger))),
        ("POST", ["search", "jql"]) => search(state, call),
        ("GET", ["search"]) => Err(refused(410, "The requested API has been removed.")),
        ("GET", ["user", "assignable", "search"]) => people(state, call),
        ("GET", ["project", key, "statuses"]) => statuses(state, key),
        (_, ["agile", ..]) if stranger => Err(refused(401, "Client must be authenticated to access this resource.")),
        ("GET", ["agile", "board"]) => Ok(boards(state, call)),
        ("GET", ["agile", "board", id, "sprint"]) => sprints(state, call, id),
        (_, ["issue", ..]) if stranger => {
            Err(refused(404, "Issue does not exist or you do not have permission to see it."))
        }
        ("GET", ["attachment", "content", id]) => file(state, id),
        (method, ["issue", key, rest @ ..]) => ticket(state, call, method, key, rest),
        _ => Err(refused(404, "No endpoint here.")),
    }
}

/// The text of a file is its name, as many times as its size asks for.
fn file(state: &State, id: &str) -> Result<Reply, Refused> {
    let missing = || refused(404, "The attachment with this id was not found.");
    let id: u64 = id.parse().map_err(|_| missing())?;
    let ticket = state.tickets.iter().find(|ticket| ticket.id == id / 100).ok_or_else(missing)?;
    let (name, bytes) = ticket.spec.files.get((id % 100) as usize).ok_or_else(missing)?;
    let body = name.bytes().cycle().take(*bytes as usize).collect();
    Ok(Reply { status: 200, headers: Vec::new(), body: Payload::File(body) })
}

fn ticket(state: &mut State, call: &Call, method: &str, key: &str, rest: &[&str]) -> Result<Reply, Refused> {
    match (method, rest) {
        ("GET", []) => {
            let wanted: Vec<&str> = call.query.get("fields").unwrap_or("*all").split(',').collect();
            let mut ticket = json::ticket(state, state.find(key)?, &wanted);
            let expand = call.query.get("expand").unwrap_or_default();
            for part in ["names", "schema"].into_iter().filter(|part| expand.split(',').any(|asked| asked == *part)) {
                ticket[part] = json::about_fields(state, &ticket["fields"], part);
            }
            Ok(Reply::json(200, ticket))
        }
        ("GET", ["remotelink"]) => Ok(Reply::json(200, json::pages(state.find(key)?))),
        ("GET", ["comment"]) => {
            let mut all: Vec<_> = state.find(key)?.comments.iter().collect();
            if call.query.get("orderBy") == Some("-created") {
                all.reverse();
            }
            let all = all.into_iter().map(|c| json::comment(state, c)).collect();
            Ok(Reply::json(200, page(state, call, "comments", all)))
        }
        ("GET", ["changelog"]) => {
            let all = state.find(key)?.history.iter().map(|c| json::change(state, c)).collect();
            Ok(Reply::json(200, page(state, call, "values", all)))
        }
        ("GET", ["transitions"]) => {
            let with_fields = call.query.get("expand").is_some_and(|e| e.contains("transitions.fields"));
            let ticket = state.find(key)?;
            let moves = workflow::moves(&ticket.spec.kind, ticket.status);
            let moves: Value = moves.iter().map(|m| json::transition(m, with_fields)).collect();
            Ok(Reply::json(200, object!({ "expand": "transitions", "transitions": moves })))
        }
        ("POST", ["transitions"]) => transition(state, call, key),
        ("POST", ["comment"]) => {
            if let Some(reason) = document::fault(&call.body["body"]) {
                return Err(on_field("comment", format!("Comment body is not valid! {reason}")));
            }
            let id = state.say(key, call.by, call.body["body"].clone(), Value::Null)?;
            let said = state.find(key)?.comments.iter().find(|c| c.id == id).map(|c| json::comment(state, c));
            Ok(Reply::json(201, said.unwrap_or_default()))
        }
        ("PUT", ["assignee"]) => {
            let to = match &call.body["accountId"] {
                Value::Null if call.body.get("accountId").is_none() => {
                    return Err(refused(400, "One of 'accountId', 'name' or 'key' is missing."));
                }
                Value::Null => None,
                id => Some(named(state, id).ok_or_else(|| on_field("assignee", "The user does not exist."))?),
            };
            state.change(key, call.by, "assignee", |ticket| {
                let from = std::mem::replace(&mut ticket.spec.assignee, to.clone());
                (from.unwrap_or_default(), to.unwrap_or_default())
            })?;
            Ok(Reply::done())
        }
        ("PUT", []) => edit(state, call, key),
        _ => Err(refused(404, "No endpoint here.")),
    }
}

/// A part of a list, in the shape that the comments and the history share.
fn page(state: &State, call: &Call, name: &str, all: Vec<Value>) -> Value {
    let size = call.query.number("maxResults").unwrap_or(100).min(100).min(state.page.unwrap_or(100));
    let start = call.query.number("startAt").unwrap_or(0);
    let total = all.len();
    let items: Vec<Value> = all.into_iter().skip(start).take(size).collect();
    let last = start + items.len() >= total;
    object!({ "startAt": start, "maxResults": size, "total": total, "isLast": last, name: items })
}

/// The name of the person with this account.
fn named(state: &State, id: &Value) -> Option<String> {
    let id = id.as_str()?;
    state.people.iter().find(|name| account(name) == id).cloned()
}

fn search(state: &mut State, call: &Call) -> Result<Reply, Refused> {
    let search = jql::parse(call.body["jql"].as_str().unwrap_or_default()).map_err(|e| refused(400, e))?;
    let at = state.tick();
    let now = Now { by: call.by, at, sprints: &state.sprints };
    let is_project = |name: &str| state.tickets.iter().any(|t| t.project().eq_ignore_ascii_case(name));
    if let Some(missing) = search.values("project").into_iter().find(|name| !is_project(name)) {
        return Err(refused(400, format!("The value '{missing}' does not exist for the field 'project'.")));
    }
    let is_sprint = |id: &str| (1..=state.sprints.len()).any(|known| known.to_string() == id);
    if let Some(missing) = search.values("sprint").into_iter().find(|id| !is_sprint(id)) {
        let reason = "does not exist or you do not have permission to view it.";
        return Err(refused(400, format!("Sprint with name '{missing}' {reason}")));
    }
    // A stranger sees no ticket, and the answer is still a success.
    let mut found: Vec<&Ticket> =
        state.tickets.iter().filter(|t| !call.by.is_empty() && search.holds(t, &now)).collect();
    found.sort_by(|a, b| search.compare(a, b));

    let start = match call.body["nextPageToken"].as_str() {
        None => 0,
        Some(token) => token
            .strip_prefix("next-")
            .and_then(|n| n.parse().ok())
            .ok_or_else(|| refused(400, "The provided next page token is invalid."))?,
    };
    let asked = call.body["maxResults"].as_u64().unwrap_or(50) as usize;
    let size = asked.min(state.page.unwrap_or(100));
    let wanted: Vec<&str> = call.body["fields"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let issues: Vec<Value> = found.iter().skip(start).take(size).map(|t| json::ticket(state, t, &wanted)).collect();
    let end = start + issues.len();
    let mut out = object!({ "issues": issues, "isLast": end >= found.len() });
    if end < found.len() {
        out["nextPageToken"] = format!("next-{end}").into();
    }
    Ok(Reply::json(200, out))
}

fn statuses(state: &State, project: &str) -> Result<Reply, Refused> {
    if !state.tickets.iter().any(|ticket| ticket.project().eq_ignore_ascii_case(project)) {
        return Err(refused(404, "No project could be found with this key."));
    }
    let all: Vec<Value> = workflow::STATUSES.iter().map(json::status).collect();
    let kinds = ["Bug", "Task"].map(|name| object!({ "name": name, "subtask": false, "statuses": all }));
    Ok(Reply::json(200, kinds.as_slice().into()))
}

fn boards(state: &State, call: &Call) -> Reply {
    let text = call.query.get("name").unwrap_or_default().to_lowercase();
    let all = state.boards.iter().enumerate().filter(|(_, spec)| spec.name.to_lowercase().contains(&text));
    let all = all.map(|(index, spec)| json::board(state, index, spec)).collect();
    Reply::json(200, page(state, call, "values", all))
}

fn sprints(state: &State, call: &Call, id: &str) -> Result<Reply, Refused> {
    let missing = || {
        refused(
            404,
            "Requested board cannot be viewed because it either does not exist or you do not have permission to view it.",
        )
    };
    let place = id.parse::<usize>().ok().and_then(|id| id.checked_sub(1)).ok_or_else(missing)?;
    let board = state.boards.get(place).ok_or_else(missing)?;
    if board.kind == "kanban" {
        return Err(refused(400, "The board does not support sprints"));
    }
    let states: Vec<&str> = call.query.get("state").unwrap_or("active,closed,future").split(',').collect();
    Ok(Reply::json(200, page(state, call, "values", json::sprints(state, board, &states))))
}

fn people(state: &State, call: &Call) -> Result<Reply, Refused> {
    state.find(call.query.get("issueKey").unwrap_or_default())?;
    let text = call.query.get("query").ok_or_else(|| refused(400, "The query is missing."))?.to_lowercase();
    let matches = |name: &&String| name.to_lowercase().split(' ').any(|word| word.starts_with(&text));
    let mut found: Vec<Value> = state.people.iter().filter(matches).map(|name| json::person(state, name)).collect();
    // Jira also gives the accounts of the apps and the accounts that are closed.
    if text.is_empty() {
        let account = |id: &str, name: &str, kind: &str, active: bool| object!({ "accountId": id, "displayName": name, "accountType": kind, "active": active });
        found.push(account("app-1", "Automation", "app", true));
        found.push(account("712020:gone", "Gone", "atlassian", false));
    }
    Ok(Reply::json(200, Value::Array(found)))
}

fn transition(state: &mut State, call: &Call, key: &str) -> Result<Reply, Refused> {
    let ticket = state.find(key)?;
    let id = call.body["transition"]["id"].as_str().unwrap_or_default();
    let moves = workflow::moves(&ticket.spec.kind, ticket.status);
    let Some(one) = moves.iter().find(|m| m.id == id) else {
        return Err(refused(400, format!("Transition id '{id}' is not valid for this issue.")));
    };
    let resolution = call.body["fields"]["resolution"]["name"].as_str();
    match resolution {
        None if one.asks => return Err(on_field("resolution", "Resolution is required.")),
        Some(_) if !one.asks => {
            let reason = "Field 'resolution' cannot be set. It is not on the appropriate screen, or unknown.";
            return Err(on_field("resolution", reason));
        }
        Some(name) if !workflow::RESOLUTIONS.contains(&name) => {
            return Err(on_field("resolution", format!("Resolution name '{name}' is not valid")));
        }
        _ => {}
    }
    state.move_to(key, call.by, one.to.name, resolution.map(String::from))?;
    Ok(Reply::done())
}

/// Only the field of the owner can change here.
fn edit(state: &mut State, call: &Call, key: &str) -> Result<Reply, Refused> {
    state.find(key)?;
    let empty = serde_json::Map::new();
    let fields = call.body["fields"].as_object().unwrap_or(&empty);
    if let Some(other) = fields.keys().find(|name| *name != OWNER) {
        let reason = format!("Field '{other}' cannot be set. It is not on the appropriate screen, or unknown.");
        return Err(on_field(other, reason));
    }
    let people: Vec<&Value> = match (&call.body["fields"][OWNER], state.many_owners) {
        (Value::Null, _) => Vec::new(),
        (Value::Array(people), true) => people.iter().collect(),
        (one @ Value::Object(_), false) => vec![one],
        (_, true) => return Err(on_field(OWNER, "data was not an array")),
        (_, false) => return Err(on_field(OWNER, "expected an object")),
    };
    let missing = || on_field(OWNER, "The user does not exist.");
    let names: Vec<String> =
        people.iter().map(|p| named(state, &p["accountId"]).ok_or_else(missing)).collect::<Result<_, _>>()?;
    state.change(key, call.by, "Owner", |ticket| {
        let from = std::mem::replace(&mut ticket.spec.owners, names.clone());
        (from.join(", "), names.join(", "))
    })?;
    Ok(Reply::done())
}
