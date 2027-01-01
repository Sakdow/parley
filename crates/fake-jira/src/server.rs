use crate::{
    BoardSpec, Effect, Fault, SprintSpec, TicketSpec, Write, document,
    query::{Query, decode},
    routes::{Call, Payload, Reply, answer},
    state::State,
};
use anyhow::{Context, Result};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::State as Shared,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header},
    middleware::map_response,
    response::{IntoResponse, Response},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::Value;
use std::{
    net::Ipv4Addr,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};
use tokio::{net::TcpListener, task::JoinHandle};

#[derive(Clone, Default)]
struct Store(Arc<Mutex<State>>);

impl Store {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn slug(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

/// The token that the server accepts for this person, with [`email`].
pub fn token(name: &str) -> String {
    format!("token-{}", slug(name))
}

pub fn email(name: &str) -> String {
    format!("{}@tracker.test", slug(name))
}

/// The identifier of the account of this person.
pub fn account(name: &str) -> String {
    format!("712020:{}", slug(name))
}

#[derive(Default)]
pub struct Builder {
    people: Vec<String>,
    sprints: Vec<SprintSpec>,
    boards: Vec<BoardSpec>,
    tickets: Vec<TicketSpec>,
    many_owners: bool,
    page: Option<usize>,
    port: u16,
}

impl Builder {
    /// The people that a ticket names exist without this call.
    pub fn person(mut self, name: &str) -> Self {
        self.people.push(name.into());
        self
    }

    pub fn sprint(mut self, spec: SprintSpec) -> Self {
        self.sprints.push(spec);
        self
    }

    /// The first board has the id 1.
    pub fn board(mut self, spec: BoardSpec) -> Self {
        self.boards.push(spec);
        self
    }

    pub fn ticket(mut self, spec: TicketSpec) -> Self {
        self.tickets.push(spec);
        self
    }

    /// The field of the owner holds a list of people. It holds one person by default.
    pub fn many_owners(mut self) -> Self {
        self.many_owners = true;
        self
    }

    /// The largest page of each list. Jira can also give less than the client asks.
    pub fn page(mut self, size: usize) -> Self {
        self.page = Some(size);
        self
    }

    /// A free port by default.
    pub fn port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    pub async fn start(self) -> Result<FakeJira> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, self.port))
            .await
            .with_context(|| format!("Port {} is not free. Choose another one.", self.port))?;
        let url = format!("http://{}", listener.local_addr()?);
        let store = Store::default();
        {
            let mut state = store.lock();
            state.base_url = url.clone();
            state.boards = self.boards;
            (state.sprints, state.many_owners, state.page) = (self.sprints, self.many_owners, self.page);
            self.people.iter().for_each(|name| state.add_person(name));
            self.tickets.into_iter().for_each(|spec| state.add(spec));
        }
        // A connection that stays open would answer after the end of the server.
        let close = |mut response: Response| async {
            response.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
            response
        };
        let app = Router::new().fallback(handle).layer(map_response(close)).with_state(store.clone());
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(FakeJira { url, store, task })
    }
}

/// A server that runs until the value is dropped.
pub struct FakeJira {
    url: String,
    store: Store,
    task: JoinHandle<()>,
}

impl Drop for FakeJira {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeJira {
    pub fn builder() -> Builder {
        Builder::default()
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn ticket_url(&self, key: &str) -> String {
        format!("{}/browse/{key}", self.url)
    }

    /// The server makes this error for the next requests that match.
    pub fn fail(&self, fault: Fault) {
        self.store.lock().faults.push(fault);
    }

    /// The token of this person stops to work. Jira then answers as to a stranger.
    pub fn revoke(&self, name: &str) {
        self.store.lock().revoked.push(name.into());
    }

    /// What the server received, in order. Reads and searches are not here.
    pub fn writes(&self) -> Vec<Write> {
        self.store.lock().writes.clone()
    }

    /// Each request as `GET /rest/api/3/myself`, without its query.
    pub fn requests(&self) -> Vec<String> {
        self.store.lock().requests.clone()
    }

    pub fn forget_requests(&self) {
        self.store.lock().requests.clear();
    }

    pub fn add(&self, spec: TicketSpec) {
        self.store.lock().add(spec);
    }

    /// The active sprint of the team ends, and this one starts.
    pub fn turn_sprint(&self, from: &str, to: &str) {
        for sprint in &mut self.store.lock().sprints {
            if sprint.name == from {
                *sprint = SprintSpec::closed(from, 0);
            } else if sprint.name == to {
                *sprint = SprintSpec::active(to);
            }
        }
    }

    pub fn remove(&self, key: &str) {
        self.store.lock().tickets.retain(|t| t.spec.key != key);
    }

    /// Someone writes a comment on the web page of the ticket.
    pub fn say(&self, key: &str, author: &str, text: &str) {
        self.say_with(key, author, text, Value::Null);
    }

    /// The same, with other fields of the comment. See [`TicketSpec::say_with`].
    pub fn say_with(&self, key: &str, author: &str, text: &str, more: Value) {
        let _ = self.store.lock().say(key, author, document::of(text), more);
    }

    /// Someone removes the last comment of the ticket.
    pub fn unsay(&self, key: &str) {
        let mut state = self.store.lock();
        let at = state.tick();
        if let Some(ticket) = state.tickets.iter_mut().find(|t| t.spec.key == key) {
            ticket.comments.pop();
            ticket.updated = at;
        }
    }

    /// Someone changes what the ticket says, without its status, its people and its comments.
    pub fn edit(&self, key: &str, edit: impl FnOnce(TicketSpec) -> TicketSpec) {
        let _ = self.store.lock().edit(key, edit);
    }

    /// Someone gives the ticket to another person.
    pub fn assign(&self, key: &str, by: &str, to: &str) {
        let mut state = self.store.lock();
        state.add_person(to);
        let _ = state.change(key, by, "assignee", |ticket| {
            let from = ticket.spec.assignee.replace(to.into());
            (from.unwrap_or_default(), to.into())
        });
    }

    /// Someone moves the ticket on the web page. The workflow does not limit this call.
    pub fn move_to(&self, key: &str, by: &str, status: &str) {
        let _ = self.store.lock().move_to(key, by, status, None);
    }

    /// The name of the status and the resolution.
    pub fn status(&self, key: &str) -> Option<(String, Option<String>)> {
        self.store.lock().find(key).ok().map(|t| (t.status.name.to_string(), t.resolution.clone()))
    }

    pub fn assignee(&self, key: &str) -> Option<String> {
        self.store.lock().find(key).ok()?.spec.assignee.clone()
    }

    pub fn owners(&self, key: &str) -> Vec<String> {
        self.store.lock().find(key).map(|t| t.spec.owners.clone()).unwrap_or_default()
    }

    /// The author and the document of each comment.
    pub fn comments(&self, key: &str) -> Vec<(String, Value)> {
        let state = self.store.lock();
        let comments = state.find(key).map(|t| t.comments.as_slice()).unwrap_or_default();
        comments.iter().map(|c| (c.author.clone(), c.body.clone())).collect()
    }
}

/// The person of the header `Authorization`. Empty for a wrong email, a wrong token or a token that is revoked.
fn person(state: &State, headers: &HeaderMap) -> String {
    let header = headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).unwrap_or_default();
    let decoded = header.strip_prefix("Basic ").and_then(|h| BASE64_STANDARD.decode(h).ok()).unwrap_or_default();
    let pair = String::from_utf8(decoded).unwrap_or_default();
    let is = |name: &&String| pair == format!("{}:{}", email(name), token(name)) && !state.revoked.contains(name);
    state.people.iter().find(is).cloned().unwrap_or_default()
}

async fn handle(Shared(store): Shared<Store>, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Response {
    let path = uri.path();
    store.lock().requests.push(format!("{method} {path}"));
    let agile = path.strip_prefix("/rest/agile/1.0/");
    let Some(api) = agile.or_else(|| path.strip_prefix("/rest/api/3/")) else {
        return reply(web_page(&store.lock(), path));
    };
    let first = agile.map(|_| "agile".to_string());
    let parts: Vec<String> = first.into_iter().chain(api.trim_end_matches('/').split('/').map(decode)).collect();
    let by = person(&store.lock(), &headers);
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let query = Query::parse(uri.query().unwrap_or_default());
    let call = Call { by: &by, method: method.as_str(), path: &parts, query: &query, body: &body };

    let fault = {
        let mut state = store.lock();
        let fault = state.faults.iter_mut().find(|f| f.matches(method.as_str(), path));
        fault.map(|f| {
            f.times -= 1;
            f.effect.clone()
        })
    };
    let run = |answered: bool| {
        let mut state = store.lock();
        let out = answer(&mut state, &call);
        log(&mut state, &call, path, if answered { out.status } else { 0 });
        out
    };
    let mut out = match fault {
        None => run(true),
        Some(Effect::Status(status, message)) => {
            log(&mut store.lock(), &call, path, status);
            Reply::error(status, &message)
        }
        Some(Effect::Redirect(to)) => {
            log(&mut store.lock(), &call, path, 302);
            Reply { status: 302, headers: vec![("location", to)], body: Payload::Empty }
        }
        Some(Effect::Slow(delay)) => {
            let out = run(true);
            tokio::time::sleep(delay).await;
            out
        }
        Some(Effect::Silent) => return std::future::pending().await,
        Some(Effect::Lost) => {
            run(false);
            return std::future::pending().await;
        }
        Some(Effect::Hidden(status)) => {
            run(false);
            Reply::error(status, "")
        }
    };
    if by.is_empty() {
        out.headers.push(("x-seraph-loginreason", "AUTHENTICATED_FAILED".into()));
    }
    reply(out)
}

fn log(state: &mut State, call: &Call, path: &str, status: u16) {
    if call.writes() {
        let (by, method, path) = (call.by.to_string(), call.method.to_string(), path.to_string());
        state.writes.push(Write { by, method, path, body: call.body.clone(), status });
    }
}

/// A short page, so a link to a ticket opens in a browser.
fn web_page(state: &State, path: &str) -> Reply {
    let found = path.strip_prefix("/browse/").and_then(|key| state.find(key).ok());
    let Some(ticket) = found else { return Reply::error(404, "Not found") };
    let title = ticket.spec.title.replace('&', "&amp;").replace('<', "&lt;");
    let body = format!("<!doctype html><title>{title}</title><h1>{title}</h1><p>{}</p>", ticket.spec.key);
    Reply { status: 200, headers: Vec::new(), body: Payload::Html(body) }
}

fn reply(reply: Reply) -> Response {
    let (kind, body) = match reply.body {
        Payload::Json(value) => ("application/json;charset=UTF-8", Body::from(value.to_string())),
        Payload::Html(text) => ("text/html;charset=UTF-8", Body::from(text)),
        Payload::File(bytes) => ("application/octet-stream", Body::from(bytes)),
        Payload::Empty => ("text/plain", Body::empty()),
    };
    let status = StatusCode::from_u16(reply.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut response = (status, [(header::CONTENT_TYPE, kind)], body).into_response();
    for (name, value) in reply.headers {
        if let Ok(value) = value.parse() {
            response.headers_mut().insert(HeaderName::from_static(name), value);
        }
    }
    response
}
