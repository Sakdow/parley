use crate::{
    json,
    paging::{Page, Query, page},
    state::{Pull, Refused, ReviewInput, ReviewState, State, not_found},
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
    Text(String),
    Html(String),
    Empty,
}

impl Reply {
    pub fn json(status: u16, value: Value) -> Self {
        Self { status, headers: Vec::new(), body: Payload::Json(value) }
    }

    pub fn error(status: u16, message: &str) -> Self {
        Self::json(status, object!({ "message": message, "url": "/api/swagger" }))
    }

    fn list(page: Page<Value>, call: &Call, base: &str) -> Self {
        let mut reply = Self::json(200, Value::Array(page.items));
        reply.headers.push(("X-Total-Count", page.total.to_string()));
        if let Some(next) = page.next {
            let link = format!("<{base}/api/v1/{}?page={next}>; rel=\"next\"", call.path.join("/"));
            reply.headers.push(("Link", link));
        }
        reply
    }
}

/// A request to the API. `path` has the parts after `/api/v1/`.
pub struct Call<'a> {
    pub by: &'a str,
    pub method: &'a str,
    pub path: &'a [String],
    pub query: &'a Query,
    pub body: &'a Value,
    /// Stops a new review after this number of comments.
    pub half: Option<usize>,
}

pub fn answer(state: &mut State, call: &Call) -> Reply {
    route(state, call).unwrap_or_else(|(status, message)| Reply::error(status, &message))
}

fn route(state: &mut State, call: &Call) -> Result<Reply, Refused> {
    let path: Vec<&str> = call.path.iter().map(String::as_str).collect();
    match (call.method, path.as_slice()) {
        ("GET", ["version"]) => Ok(Reply::json(200, object!({ "version": "1.25.5" }))),
        ("GET", ["user"]) => Ok(Reply::json(200, json::user(state, call.by))),
        ("GET", ["repos", "issues", "search"]) => Ok(search(state, call)),
        (method, ["repos", owner, name, rest @ ..]) => {
            let slug = format!("{owner}/{name}");
            if !state.repos.iter().any(|r| r.eq_ignore_ascii_case(&slug)) {
                return Err(not_found());
            }
            in_repo(state, call, &slug, method, rest)
        }
        _ => Err(not_found()),
    }
}

fn search(state: &State, call: &Call) -> Reply {
    let (asked, mine) = (call.query.is_true("review_requested"), call.query.is_true("created"));
    let wanted = |p: &&Pull| {
        let open = match call.query.get("state") {
            Some("all") => true,
            Some("closed") => p.closed,
            _ => !p.closed,
        };
        open && (!asked || p.waits_for(call.by)) && (!mine || p.spec.author == call.by)
    };
    let mut pulls: Vec<_> = state.pulls.iter().filter(wanted).collect();
    pulls.sort_by_key(|p| std::cmp::Reverse((p.created, p.id)));
    let items = pulls.into_iter().map(|p| json::issue(state, p)).collect();
    Reply::list(page(items, call.query, 20), call, &state.base_url)
}

fn in_repo(state: &mut State, call: &Call, slug: &str, method: &str, rest: &[&str]) -> Result<Reply, Refused> {
    match (method, rest) {
        ("POST", ["pulls"]) => {
            let field = |key: &str| call.body[key].as_str().unwrap_or_default();
            let number = state.open(slug, call.by, field("title"), field("body"), (field("head"), field("base")))?;
            Ok(Reply::json(201, json::pull(state, find(state, slug, number)?)))
        }
        ("GET", ["commits", sha, "status"]) => {
            Ok(Reply::json(200, json::checks(state.pulls.iter().find(|p| p.head_sha == *sha))))
        }
        ("GET", ["issues", number, "comments"]) => {
            let pull = find(state, slug, parse(number)?)?;
            Ok(Reply::json(200, pull.said.iter().map(|s| json::said(state, pull, s)).collect()))
        }
        ("POST", ["issues", number, "comments"]) => {
            let number = parse(number)?;
            let body = call.body["body"].as_str().unwrap_or_default();
            if body.trim().is_empty() {
                return Err((422, "body is empty".into()));
            }
            let id = state.say(slug, number, call.by, body);
            let pull = find(state, slug, number)?;
            let said = pull.said.iter().find(|s| s.id == id).ok_or_else(not_found)?;
            Ok(Reply::json(201, json::said(state, pull, said)))
        }
        (_, ["pulls", number]) if number.ends_with(".diff") && method == "GET" => {
            let pull = find(state, slug, parse(number.trim_end_matches(".diff"))?)?;
            Ok(Reply { status: 200, headers: Vec::new(), body: Payload::Text(pull.spec.diff.clone()) })
        }
        (_, ["pulls", number, tail @ ..]) if number.parse::<u32>().is_ok() => {
            on_pull(state, call, slug, parse(number)?, method, tail)
        }
        ("GET", ["pulls", base, head @ ..]) => {
            let head = head.join("/");
            let same = |p: &&Pull| p.spec.slug == slug && p.spec.base == *base && p.spec.head == head;
            let pull = state.pulls.iter().rev().find(same).ok_or_else(not_found)?;
            Ok(Reply::json(200, json::pull(state, pull)))
        }
        _ => Err(not_found()),
    }
}

fn on_pull(
    state: &mut State,
    call: &Call,
    slug: &str,
    number: u32,
    method: &str,
    tail: &[&str],
) -> Result<Reply, Refused> {
    let pull = find(state, slug, number)?;
    match (method, tail) {
        ("GET", []) => Ok(Reply::json(200, json::pull(state, pull))),
        ("GET", ["commits"]) => {
            let commits = (0..pull.spec.commits).map(|i| object!({ "sha": crate::state::sha(&format!("{i}")) }));
            Ok(Reply::list(page(commits.collect(), call.query, 30), call, &state.base_url))
        }
        ("GET", ["reviews"]) => {
            let reviews = json::reviews(state, pull, call.by);
            Ok(Reply::list(page(reviews, call.query, 30), call, &state.base_url))
        }
        ("GET", ["reviews", id, "comments"]) => {
            let id: u64 = parse(id)?;
            let review = pull.reviews.iter().find(|r| r.id == id).ok_or_else(not_found)?;
            Ok(Reply::json(200, review.remarks.iter().map(|r| json::remark(state, pull, review, r)).collect()))
        }
        ("POST", ["reviews"]) => {
            let id = state.review(slug, number, call.by, &review_input(call.body), call.half)?;
            let pull = find(state, slug, number)?;
            let review = pull.reviews.iter().find(|r| r.id == id).ok_or_else(not_found)?;
            Ok(Reply::json(200, json::review(state, pull, review)))
        }
        ("DELETE", ["reviews", id]) => {
            state.delete_review(slug, number, call.by, parse(id)?)?;
            Ok(Reply { status: 204, headers: Vec::new(), body: Payload::Empty })
        }
        ("POST", ["requested_reviewers"]) => {
            let logins = call.body["reviewers"].as_array().cloned().unwrap_or_default();
            logins.iter().filter_map(Value::as_str).for_each(|login| state.ask(slug, number, login));
            Ok(Reply::json(201, object!([])))
        }
        ("POST", ["merge"]) if pull.spec.conflict || pull.spec.draft || pull.closed => {
            Err((405, "Please try again later".into()))
        }
        ("POST", ["merge"]) => {
            state.touch(slug, number, |pull, _| (pull.merged, pull.closed) = (true, true));
            Ok(Reply { status: 200, headers: Vec::new(), body: Payload::Empty })
        }
        _ => Err(not_found()),
    }
}

pub fn review_input(body: &Value) -> ReviewInput {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let remark = |c: &Value| {
        let old = c["old_position"].as_i64().unwrap_or(0);
        let line = if old > 0 { -old } else { c["new_position"].as_i64().unwrap_or(0) };
        (text(&c["path"]), line, text(&c["body"]))
    };
    ReviewInput {
        event: ReviewState::parse(body["event"].as_str().unwrap_or_default()),
        body: text(&body["body"]),
        commit: text(&body["commit_id"]),
        remarks: body["comments"].as_array().map(|c| c.iter().map(remark).collect()).unwrap_or_default(),
    }
}

fn find<'a>(state: &'a State, slug: &str, number: u32) -> Result<&'a Pull, Refused> {
    state.pull(slug, number).ok_or_else(not_found)
}

fn parse<T: std::str::FromStr>(text: &str) -> Result<T, Refused> {
    text.parse().map_err(|_| not_found())
}
