use super::Timeouts;
use crate::{Address, Token, TrackerError, limits, tracker::Result};
use reqwest::{
    Client, Method, RequestBuilder, Response, StatusCode, Url,
    header::{self, HeaderMap, HeaderValue},
    redirect::Policy,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Two clients, because a redirect turns a `POST` into a `GET`. A write and a search never follow one.
pub struct Http {
    follows: Client,
    stays: Client,
    email: String,
    token: Token,
    timeouts: Timeouts,
}

#[derive(Default)]
pub struct Answer {
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.body).map_err(|e| TrackerError::Unreadable(e.to_string()))
    }

    /// Jira can take a wrong token for a stranger. It then answers with success and empty lists, and says it only here.
    fn is_for_a_stranger(&self) -> bool {
        let reasons = self.headers.get_all("x-seraph-loginreason");
        reasons.iter().any(|r| ["AUTHENTICATED_FAILED", "AUTHENTICATION_DENIED"].iter().any(|word| r == word))
    }
}

impl Http {
    pub fn new(address: &Address, token: &Token, timeouts: Timeouts) -> Result<Self> {
        let email = address.email.trim();
        if email.is_empty() || token.is_empty() {
            return Err(TrackerError::Invalid(
                "The tracker needs an email and a token. Enter them in the settings.".into(),
            ));
        }
        let headers = HeaderMap::from_iter([(header::ACCEPT, HeaderValue::from_static("application/json"))]);
        let client = |redirects: Policy| {
            Client::builder()
                .user_agent("tracker-client")
                .default_headers(headers.clone())
                .connect_timeout(timeouts.connect)
                .redirect(redirects)
                .build()
                .map_err(|e| TrackerError::Invalid(format!("The network client does not start: {e}")))
        };
        Ok(Self {
            follows: client(Policy::limited(3))?,
            stays: client(Policy::none())?,
            email: email.into(),
            token: token.clone(),
            timeouts,
        })
    }

    /// A file. Jira sends it from another address, which does not get the token.
    pub async fn file(&self, url: Url) -> Result<Vec<u8>> {
        let path = url.path().to_string();
        let request = || self.follows.get(url.clone()).header(header::ACCEPT, "*/*");
        Ok(self.read(&path, request).await?.body)
    }

    pub async fn get(&self, url: Url) -> Result<Answer> {
        let path = url.path().to_string();
        self.read(&path, || self.follows.get(url.clone())).await
    }

    /// A search is a `POST` that changes nothing, so it tries again.
    pub async fn ask(&self, url: Url, body: &Value) -> Result<Answer> {
        let path = url.path().to_string();
        self.read(&path, || with(self.stays.post(url.clone()), body)).await
    }

    async fn read(&self, path: &str, request: impl Fn() -> RequestBuilder + Send + Sync) -> Result<Answer> {
        let mut pauses = self.timeouts.retries.into_iter();
        loop {
            // Jira counts the requests, so a 429 waits for the next read of the app.
            let error = match self.once(request()).await {
                Err(error @ (TrackerError::Offline(_) | TrackerError::Broken(500..))) => error,
                done => return done,
            };
            let Some(pause) = pauses.next() else { return Err(on(path, error)) };
            tracing::debug!(%error, "read again");
            tokio::time::sleep(pause).await;
        }
    }

    async fn once(&self, request: RequestBuilder) -> Result<Answer> {
        let request = request.basic_auth(&self.email, Some(self.token.expose())).timeout(self.timeouts.read);
        let response = request.send().await.map_err(offline)?;
        let status = response.status();
        let answer = receive(response).await?;
        if status.is_success() && !answer.is_for_a_stranger() { Ok(answer) } else { Err(refusal(status, &answer)) }
    }

    pub async fn write(&self, method: Method, url: Url, body: &Value) -> Result<Answer> {
        let unsure = |error: TrackerError| match error {
            TrackerError::Offline(reason) => TrackerError::Unsure(reason),
            other => TrackerError::Unsure(other.to_string()),
        };
        let request = with(self.stays.request(method, url), body);
        let request = request.basic_auth(&self.email, Some(self.token.expose())).timeout(self.timeouts.write);
        let response = request.send().await.map_err(|e| {
            let never_left = e.is_connect() || e.is_builder();
            if never_left { offline(e) } else { unsure(offline(e)) }
        })?;
        let status = response.status();
        let answer = receive(response).await;
        if status.is_success() {
            return answer.map_err(unsure);
        }
        match refusal(status, &answer.unwrap_or_default()) {
            // A proxy answers these while Jira can still be at work.
            TrackerError::Broken(status @ 502..=504) => Err(TrackerError::Unsure(format!("status {status}"))),
            error => Err(error),
        }
    }
}

fn with(request: RequestBuilder, body: &Value) -> RequestBuilder {
    request.header(header::CONTENT_TYPE, "application/json").body(body.to_string())
}

async fn receive(mut response: Response) -> Result<Answer> {
    let headers = std::mem::take(response.headers_mut());
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(offline)? {
        if body.len() + chunk.len() > limits::MAX_ANSWER {
            return Err(TrackerError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Answer { headers, body })
}

/// Says which read failed, so a slow request shows in the logs.
fn on(path: &str, error: TrackerError) -> TrackerError {
    match error {
        TrackerError::Offline(reason) => TrackerError::Offline(format!("{reason}, {path}")),
        other => other,
    }
}

/// The address can hold a private name, so the reason does not repeat it.
fn offline(error: reqwest::Error) -> TrackerError {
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
    TrackerError::Offline(reason)
}

fn refusal(status: StatusCode, answer: &Answer) -> TrackerError {
    if answer.is_for_a_stranger() {
        return TrackerError::Unauthorized;
    }
    let message = message(answer);
    match status.as_u16() {
        300..=399 => TrackerError::Moved,
        401 => TrackerError::Unauthorized,
        403 => TrackerError::Forbidden(message),
        404 => TrackerError::NotFound,
        429 | 500.. => TrackerError::Broken(status.as_u16()),
        _ if message.is_empty() => TrackerError::Refused(format!("status {status}")),
        _ => TrackerError::Refused(message),
    }
}

/// The sentences of Jira. The key of `errors` is the id of a field, and its sentence already names the field.
fn message(answer: &Answer) -> String {
    let body: Value = answer.json().unwrap_or_default();
    let general = body["errorMessages"].as_array().into_iter().flatten();
    let fields = body["errors"].as_object().into_iter().flat_map(|errors| errors.values());
    let texts: Vec<&str> = general.chain(fields).chain([&body["message"]]).filter_map(Value::as_str).collect();
    texts.join(" ")
}
