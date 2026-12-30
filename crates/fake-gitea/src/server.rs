use crate::{
    Effect, Fault, PullSpec, RemarkSpec, Write,
    paging::{Query, decode},
    routes::{Call, Payload, Reply, answer, review_input},
    state::{self, State},
};
use anyhow::{Context, Result};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::State as Shared,
    http::{Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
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

/// The token that the server accepts for this user.
pub fn token(login: &str) -> String {
    format!("token-{login}")
}

#[derive(Default)]
pub struct Builder {
    users: Vec<String>,
    repos: Vec<String>,
    pulls: Vec<PullSpec>,
    port: u16,
}

impl Builder {
    /// The authors and the reviewers of the pull requests exist without this call.
    pub fn user(mut self, login: &str) -> Self {
        self.users.push(login.into());
        self
    }

    pub fn repo(mut self, slug: &str) -> Self {
        self.repos.push(slug.into());
        self
    }

    pub fn pull(mut self, spec: PullSpec) -> Self {
        self.pulls.push(spec);
        self
    }

    /// A free port by default.
    pub fn port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    pub async fn start(self) -> Result<FakeGitea> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, self.port))
            .await
            .with_context(|| format!("Port {} is not free. Choose another one.", self.port))?;
        let url = format!("http://{}", listener.local_addr()?);
        let store = Store::default();
        {
            let mut state = store.lock();
            state.base_url = url.clone();
            self.users.iter().for_each(|u| state.add_user(u));
            self.repos.iter().for_each(|r| state.add_repo(r));
            self.pulls.into_iter().for_each(|p| state.add_pull(p));
        }
        let app = Router::new().fallback(handle).with_state(store.clone());
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(FakeGitea { url, store, task })
    }
}

/// A server that runs until the value is dropped.
pub struct FakeGitea {
    url: String,
    store: Store,
    task: JoinHandle<()>,
}

impl Drop for FakeGitea {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl FakeGitea {
    pub fn builder() -> Builder {
        Builder::default()
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn pull_url(&self, slug: &str, number: u32) -> String {
        format!("{}/{slug}/pulls/{number}", self.url)
    }

    /// Every request works again.
    pub fn heal(&self) {
        self.store.lock().faults.clear();
    }

    /// The server makes this error for the next requests that match.
    pub fn fail(&self, fault: Fault) {
        self.store.lock().faults.push(fault);
    }

    /// What the server received, in order. Reads are not here.
    pub fn writes(&self) -> Vec<Write> {
        self.store.lock().writes.clone()
    }

    /// Each request as `GET /api/v1/user`, without its query.
    pub fn requests(&self) -> Vec<String> {
        self.store.lock().requests.clone()
    }

    pub fn forget_requests(&self) {
        self.store.lock().requests.clear();
    }

    pub fn add_pull(&self, spec: PullSpec) {
        self.store.lock().add_pull(spec);
    }

    /// New commits arrive on the head branch.
    pub fn push(&self, slug: &str, number: u32, diff: &str) {
        self.store.lock().touch(slug, number, |pull, at| {
            pull.push(state::sha(&format!("{slug}#{number} {at}")), diff, at);
        });
    }

    /// As [`Self::push`], for a test with a real repository.
    pub fn push_commit(&self, slug: &str, number: u32, diff: &str, sha: &str) {
        self.store.lock().touch(slug, number, |pull, at| pull.push(sha.into(), diff, at));
    }

    pub fn merge(&self, slug: &str, number: u32) {
        self.store.lock().touch(slug, number, |pull, _| (pull.merged, pull.closed) = (true, true));
    }

    pub fn close(&self, slug: &str, number: u32) {
        self.store.lock().touch(slug, number, |pull, _| pull.closed = true);
    }

    /// The date of the pull request does not change, because the conflict comes from its base branch.
    pub fn set_conflict(&self, slug: &str, number: u32, conflict: bool) {
        if let Some(pull) = self.store.lock().pull_mut(slug, number) {
            pull.spec.conflict = conflict;
        }
    }

    /// Returns the id of the comment.
    pub fn remark(&self, slug: &str, number: u32, remark: RemarkSpec) -> u64 {
        self.store.lock().remark(slug, number, remark)
    }

    /// The date of the pull request does not change, as on Gitea.
    pub fn resolve(&self, slug: &str, number: u32, comment: u64, login: &str) {
        if let Some(remark) = self.store.lock().pull_mut(slug, number).and_then(|p| p.remark_mut(comment)) {
            remark.resolver = Some(login.into());
        }
    }

    /// Returns the id of the comment.
    pub fn say(&self, slug: &str, number: u32, author: &str, body: &str) -> u64 {
        self.store.lock().say(slug, number, author, body)
    }

    /// Someone changes the text of a comment.
    pub fn edit(&self, slug: &str, number: u32, comment: u64, body: &str) {
        self.store.lock().edit(slug, number, comment, body);
    }

    /// Puts a file on a comment of the conversation. Returns its id.
    pub fn attach(&self, slug: &str, number: u32, comment: u64, name: &str, bytes: &[u8]) -> String {
        self.store.lock().attach(Some((slug, number, comment)), name, bytes)
    }

    /// A file that a text can link to. Returns its id.
    pub fn upload(&self, name: &str, bytes: &[u8]) -> String {
        self.store.lock().attach(None, name, bytes)
    }

    /// Someone removes the decision of each review of this person.
    pub fn dismiss(&self, slug: &str, number: u32, login: &str) {
        self.store.lock().touch(slug, number, |pull, _| {
            pull.reviews.iter_mut().filter(|review| review.author == login).for_each(|review| review.dismissed = true);
        });
    }

    /// A review of another person, without a remark on the code.
    pub fn decide(&self, slug: &str, number: u32, login: &str, event: &str, body: &str) {
        let input = state::ReviewInput {
            event: state::ReviewState::parse(event),
            body: body.into(),
            commit: String::new(),
            remarks: Vec::new(),
        };
        let mut state = self.store.lock();
        state.add_user(login);
        let _ = state.review(slug, number, login, &input, None);
    }

    /// A review that its author did not publish, with one remark on a line.
    pub fn draft(&self, slug: &str, number: u32, login: &str, body: &str, remark: (&str, i64, &str)) {
        let (path, line, text) = remark;
        let input = state::ReviewInput {
            event: state::ReviewState::Pending,
            body: body.into(),
            commit: String::new(),
            remarks: vec![(path.into(), line, text.into())],
        };
        let mut state = self.store.lock();
        state.add_user(login);
        let _ = state.review(slug, number, login, &input, None);
    }

    pub fn ask(&self, slug: &str, number: u32, login: &str) {
        self.store.lock().ask(slug, number, login);
    }

    pub fn withdraw(&self, slug: &str, number: u32, login: &str) {
        self.store.lock().touch(slug, number, |p, _| p.asked.retain(|a| a.login.as_deref() != Some(login)));
    }

    /// The state and the texts of each review of a user, pending ones included.
    pub fn reviews(&self, slug: &str, number: u32, login: &str) -> Vec<(String, String, Vec<String>)> {
        let state = self.store.lock();
        let reviews = state.pull(slug, number).map(|p| p.reviews.as_slice()).unwrap_or_default();
        let texts = |r: &state::Review| r.remarks.iter().map(|c| c.body.clone()).collect();
        let mine = reviews.iter().filter(|r| r.author == login);
        mine.map(|r| (r.state.word().to_string(), r.body.clone(), texts(r))).collect()
    }
}

async fn handle(
    Shared(store): Shared<Store>,
    method: Method,
    uri: Uri,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path();
    store.lock().requests.push(format!("{method} {path}"));
    let api = path.strip_prefix("/api/v1/");
    let Some(api) = api.or_else(|| path.strip_prefix('/').filter(|path| path.starts_with("attachments/"))) else {
        return reply(web_page(&store.lock(), path));
    };
    let parts: Vec<String> = api.trim_end_matches('/').split('/').map(decode).collect();
    let login =
        headers.get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("token token-"));
    let known = login.filter(|l| store.lock().users.iter().any(|u| u == l));
    let by = match known {
        Some(login) => login.to_string(),
        None if parts == ["version"] => String::new(),
        None => return reply(Reply::error(401, "user does not exist [uid: 0, name: ]")),
    };
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let query = Query::parse(uri.query().unwrap_or_default());
    let last = headers.get(header::RANGE).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("bytes=-"));
    let last: Option<usize> = last.and_then(|bytes| bytes.parse().ok());

    let fault = {
        let mut state = store.lock();
        let fault = state.faults.iter_mut().find(|f| f.matches(method.as_str(), path));
        fault.map(|f| {
            f.times -= 1;
            f.effect.clone()
        })
    };
    let run = |half: Option<usize>, answered: bool| {
        let mut state = store.lock();
        if let [folder, uuid] = parts.as_slice()
            && folder == "attachments"
        {
            return file(&state, uuid);
        }
        let call = Call { by: &by, method: method.as_str(), path: &parts, query: &query, body: &body, half };
        let out = answer(&mut state, &call);
        log(&mut state, &call, path, if answered { out.status } else { 0 });
        out
    };
    let out = match fault {
        None => run(None, true),
        Some(Effect::Status(status, message)) => {
            let call = Call { by: &by, method: method.as_str(), path: &parts, query: &query, body: &body, half: None };
            log(&mut store.lock(), &call, path, status);
            Reply::error(status, &message)
        }
        Some(Effect::Half(comments)) => run(Some(comments), true),
        Some(Effect::Silent) => return std::future::pending().await,
        Some(Effect::Lost) => {
            run(None, false);
            return std::future::pending().await;
        }
        Some(Effect::Slow(comments, delay)) => {
            run(Some(comments), false);
            let mut input = review_input(&body);
            input.remarks.drain(..comments.min(input.remarks.len()));
            let store = store.clone();
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                if let [_, owner, name, _, number, ..] = parts.as_slice() {
                    let number = number.parse().unwrap_or(0);
                    let _ = store.lock().review(&format!("{owner}/{name}"), number, &by, &input, None);
                }
            });
            return std::future::pending().await;
        }
    };
    reply(end_of(out, last))
}

/// The last bytes of a text, when the client asks for a range.
fn end_of(reply: Reply, last: Option<usize>) -> Reply {
    let (Payload::Text(text), Some(last)) = (&reply.body, last) else { return reply };
    let from = text.ceil_char_boundary(text.len().saturating_sub(last));
    let range = format!("bytes {from}-{}/{}", text.len().saturating_sub(1), text.len());
    Reply { status: 206, headers: vec![("Content-Range", range)], body: Payload::Text(text[from..].into()) }
}

/// A file on the site of the forge, outside of its API.
fn file(state: &State, uuid: &str) -> Reply {
    let Some(file) = state.files.iter().find(|file| file.uuid == uuid) else { return Reply::error(404, "Not found") };
    let named = format!("inline; filename=\"{0}\"; filename*=UTF-8''{0}", file.name);
    Reply { status: 200, headers: vec![("Content-Disposition", named)], body: Payload::File(file.bytes.clone()) }
}

fn log(state: &mut State, call: &Call, path: &str, status: u16) {
    if call.method != "GET" {
        let (by, method, path) = (call.by.to_string(), call.method.to_string(), path.to_string());
        state.writes.push(Write { by, method, path, body: call.body.clone(), status });
    }
}

/// A short page, so a link to a pull request opens in a browser.
fn web_page(state: &State, path: &str) -> Reply {
    let found = state.pulls.iter().find(|p| format!("/{}/pulls/{}", p.spec.slug, p.spec.number) == path);
    let Some(pull) = found else { return Reply::error(404, "Not found") };
    let title = pull.spec.title.replace('&', "&amp;").replace('<', "&lt;");
    let body =
        format!("<!doctype html><title>{title}</title><h1>{title}</h1><p>{} #{}</p>", pull.spec.slug, pull.spec.number);
    Reply { status: 200, headers: Vec::new(), body: Payload::Html(body) }
}

fn reply(reply: Reply) -> Response {
    let (kind, body) = match reply.body {
        Payload::Json(value) => ("application/json;charset=utf-8", Body::from(value.to_string())),
        Payload::Text(text) => ("text/plain;charset=utf-8", Body::from(text)),
        Payload::Html(text) => ("text/html;charset=utf-8", Body::from(text)),
        Payload::File(bytes) => ("application/octet-stream", Body::from(bytes)),
        Payload::Empty => ("text/plain", Body::empty()),
    };
    let status = StatusCode::from_u16(reply.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut response = (status, [(header::CONTENT_TYPE, kind)], body).into_response();
    for (name, value) in reply.headers {
        if let Ok(value) = value.parse() {
            response
                .headers_mut()
                .insert(header::HeaderName::from_bytes(name.as_bytes()).unwrap_or(header::LINK), value);
        }
    }
    response
}
