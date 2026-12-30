use super::Timeouts;
use crate::{FileBytes, ForgeError, LogText, forge::Result, limits, token::Token};
use protocol::Timestamp;
use reqwest::{
    Client, Method, Response, StatusCode, Url,
    header::{self, HeaderMap, HeaderValue},
    redirect::Policy,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::{future::Future, time::Duration};
use time::{OffsetDateTime, format_description::well_known::Rfc2822};

/// Two clients, because a redirect turns a `POST` into a `GET`. A write never follows one.
pub struct Http {
    reads: Client,
    writes: Client,
    retries: [Duration; 2],
    total: Duration,
}

pub struct Answer {
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|e| ForgeError::Unreadable(e.to_string()))
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The number of items in all the pages.
    pub fn total(&self) -> Option<usize> {
        self.header("x-total-count")?.parse().ok()
    }

    /// When the server answered, by its own clock.
    pub fn at(&self) -> Option<Timestamp> {
        let at = OffsetDateTime::parse(self.header("date")?, &Rfc2822).ok()?;
        Some(Timestamp::from_secs(at.unix_timestamp()))
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }
}

impl Http {
    pub fn new(token: &Token, timeouts: Timeouts) -> Result<Self> {
        let wrong = || ForgeError::Invalid("The token has a character that a token cannot have. Copy it again.".into());
        let mut secret = HeaderValue::from_str(&format!("token {}", token.expose())).map_err(|_| wrong())?;
        secret.set_sensitive(true);
        let headers = HeaderMap::from_iter([
            (header::AUTHORIZATION, secret),
            (header::ACCEPT, HeaderValue::from_static("application/json, text/plain")),
        ]);
        let client = |timeout: Duration, redirects: Policy| {
            Client::builder()
                .user_agent("forge-client")
                .default_headers(headers.clone())
                .connect_timeout(timeouts.connect)
                .timeout(timeout)
                .redirect(redirects)
                .build()
                .map_err(|e| ForgeError::Invalid(format!("The network client does not start: {e}")))
        };
        Ok(Self {
            reads: client(timeouts.read, Policy::limited(3))?,
            writes: client(timeouts.write, Policy::none())?,
            retries: timeouts.retries,
            total: timeouts.total,
        })
    }

    pub async fn get(&self, url: Url) -> Result<Answer> {
        self.tries(&url, || self.read(url.clone(), limits::MAX_ANSWER)).await
    }

    /// Two more tries after a failure of the network or of the server, and one limit for all of them.
    async fn tries<T, F: Future<Output = Result<T>>>(&self, url: &Url, read: impl Fn() -> F) -> Result<T> {
        let tries = async {
            let mut pauses = self.retries.into_iter();
            loop {
                let error = match read().await {
                    Err(error @ (ForgeError::Offline(_) | ForgeError::Broken(_))) => error,
                    done => return done,
                };
                let Some(pause) = pauses.next() else { return Err(error) };
                tracing::debug!(%error, "read again");
                tokio::time::sleep(pause).await;
            }
        };
        let late = |_| on(url.path(), ForgeError::Offline("no answer in time".into()));
        tokio::time::timeout(self.total, tries).await.map_err(late)?
    }

    async fn read(&self, url: Url, max: usize) -> Result<Answer> {
        let path = url.path().to_string();
        let response = self.reads.get(url).send().await.map_err(|error| on(&path, offline(error)))?;
        let status = response.status();
        let answer = receive(response, max).await.map_err(|error| on(&path, error))?;
        if status.is_success() { Ok(answer) } else { Err(refusal(status, &answer)) }
    }

    /// The last lines of a text, `max` bytes at most.
    pub async fn end_of(&self, url: Url, max: usize) -> Result<LogText> {
        self.tries(&url, || self.read_end(url.clone(), max)).await
    }

    async fn read_end(&self, url: Url, max: usize) -> Result<LogText> {
        let path = url.path().to_string();
        let request = self.reads.get(url).header(header::RANGE, format!("bytes=-{max}"));
        let mut response = request.send().await.map_err(|error| on(&path, offline(error)))?;
        let status = response.status();
        if !status.is_success() {
            return Err(refusal(status, &receive(response, limits::MAX_ANSWER).await?));
        }
        let from = response.headers().get(header::CONTENT_RANGE).and_then(|range| range.to_str().ok());
        let mut is_whole = from.is_none_or(|range| range.trim_start().starts_with("bytes 0-"));
        let mut end = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| on(&path, offline(error)))? {
            end.extend_from_slice(&chunk);
            // A server without ranges sends the whole text.
            if end.len() > 2 * max {
                end.drain(..end.len() - max);
                is_whole = false;
            }
        }
        if end.len() > max {
            end.drain(..end.len() - max);
            is_whole = false;
        }
        if !is_whole && let Some(line) = end.iter().position(|byte| *byte == b'\n') {
            end.drain(..=line);
        }
        Ok(LogText { text: String::from_utf8_lossy(&end).into_owned(), is_whole })
    }

    /// A file with the name that the server gives. The server answers with a page when it does not know the token.
    pub async fn file(&self, url: Url, max: usize) -> Result<FileBytes> {
        let answer = self.tries(&url, || self.read(url.clone(), max)).await?;
        let page = || ForgeError::Invalid("The forge gave a page in the place of the file.".into());
        let told = answer.header("content-disposition").ok_or_else(page)?;
        let name = told.split("filename=").nth(1).unwrap_or_default();
        let name = match name.strip_prefix('"') {
            Some(quoted) => quoted.split('"').next(),
            None => name.split(';').next(),
        };
        Ok(FileBytes { name: name.unwrap_or_default().trim().into(), bytes: answer.body })
    }

    /// Reads the pages of a list that does not say its real length, until a page is not full. `size` is the largest page
    /// of the server. Without it, the last page is an empty one.
    pub async fn until_the_end<T: DeserializeOwned>(&self, url: Url, size: Option<usize>) -> Result<Vec<T>> {
        let full = size.unwrap_or(1).clamp(1, limits::PAGE);
        let mut pages = Vec::new();
        for page in 1..=limits::MAX_PAGES {
            let mut url = url.clone();
            let pair = [("limit", limits::PAGE.to_string()), ("page", page.to_string())];
            url.query_pairs_mut().extend_pairs(pair);
            let answer = self.get(url).await?;
            let count = answer.json::<Counted>()?.count();
            pages.push(answer.json()?);
            if count < full {
                return Ok(pages);
            }
        }
        tracing::warn!(pages = pages.len(), "too many pages, the end of the list is missing");
        Ok(pages)
    }

    /// Reads all the pages. The server can have a smaller page than the client asks, so the first page gives the size.
    pub async fn pages<T: DeserializeOwned>(&self, url: Url) -> Result<Vec<T>> {
        let mut items: Vec<T> = Vec::new();
        let mut size = limits::PAGE;
        for page in 1..=limits::MAX_PAGES {
            let mut url = url.clone();
            let pair = [("limit", limits::PAGE.to_string()), ("page", page.to_string())];
            url.query_pairs_mut().extend_pairs(pair);
            let answer = self.get(url).await?;
            let batch: Vec<T> = answer.json()?;
            let total = answer.total();
            if page == 1 && total.is_some_and(|t| t > batch.len()) {
                size = batch.len().clamp(1, limits::PAGE);
            }
            let full = batch.len() >= size;
            items.extend(batch);
            if total.map_or(!full, |total| page * size >= total) {
                return Ok(items);
            }
        }
        tracing::warn!(items = items.len(), "too many pages, the end of the list is missing");
        Ok(items)
    }

    pub async fn post(&self, url: Url, body: &Value) -> Result<Answer> {
        self.write(self.writes.post(url).header(header::CONTENT_TYPE, "application/json").body(body.to_string())).await
    }

    pub async fn patch(&self, url: Url, body: &Value) -> Result<Answer> {
        self.write(self.writes.patch(url).header(header::CONTENT_TYPE, "application/json").body(body.to_string())).await
    }

    pub async fn delete(&self, url: Url) -> Result<()> {
        self.write(self.writes.request(Method::DELETE, url)).await.map(drop)
    }

    async fn write(&self, request: reqwest::RequestBuilder) -> Result<Answer> {
        let unsure = |error: ForgeError| match error {
            ForgeError::Offline(reason) => ForgeError::Unsure(reason),
            other => ForgeError::Unsure(other.to_string()),
        };
        let response = request.send().await.map_err(|e| {
            let never_left = e.is_connect() || e.is_builder();
            if never_left { offline(e) } else { unsure(offline(e)) }
        })?;
        let status = response.status();
        let answer = receive(response, limits::MAX_ANSWER).await;
        if status.is_success() {
            return answer.map_err(unsure);
        }
        match refusal(status, &answer.unwrap_or(Answer { headers: HeaderMap::new(), body: Vec::new() })) {
            // A proxy answers these while Gitea can still be at work.
            ForgeError::Broken(status @ 502..=504) => Err(ForgeError::Unsure(format!("status {status}"))),
            error => Err(error),
        }
    }
}

/// An answer that holds a list among its fields.
#[derive(serde::Deserialize)]
struct Counted {
    #[serde(alias = "workflow_runs", alias = "jobs")]
    statuses: Option<Vec<serde::de::IgnoredAny>>,
}

impl Counted {
    fn count(&self) -> usize {
        self.statuses.as_ref().map_or(0, Vec::len)
    }
}

async fn receive(mut response: Response, max: usize) -> Result<Answer> {
    let headers = std::mem::take(response.headers_mut());
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(offline)? {
        if body.len() + chunk.len() > max {
            return Err(ForgeError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Answer { headers, body })
}

/// Says which read failed, so a slow request shows in the logs. The path holds no private name.
fn on(path: &str, error: ForgeError) -> ForgeError {
    match error {
        ForgeError::Offline(reason) => ForgeError::Offline(format!("{reason}, {path}")),
        other => other,
    }
}

/// The address can hold a private name, so the reason does not repeat it.
fn offline(error: reqwest::Error) -> ForgeError {
    let error = error.without_url();
    let reason = if error.is_timeout() {
        "no answer in time".to_string()
    } else {
        let mut deepest: &dyn std::error::Error = &error;
        while let Some(source) = deepest.source() {
            deepest = source;
        }
        deepest.to_string()
    };
    ForgeError::Offline(reason)
}

fn refusal(status: StatusCode, answer: &Answer) -> ForgeError {
    let message = answer.json::<Value>().ok().and_then(|v| v["message"].as_str().map(String::from)).unwrap_or_default();
    match status.as_u16() {
        300..=399 => ForgeError::Moved,
        401 => ForgeError::Unauthorized,
        403 => ForgeError::Forbidden(message),
        404 => ForgeError::NotFound,
        429 | 500.. => ForgeError::Broken(status.as_u16()),
        _ if message.is_empty() => ForgeError::Refused(format!("status {status}")),
        _ => ForgeError::Refused(message),
    }
}
