use std::time::Duration;

/// An error that the server makes on demand, for the next requests that match.
#[derive(Debug, Clone)]
pub struct Fault {
    pub(crate) method: &'static str,
    pub(crate) path: String,
    pub(crate) effect: Effect,
    pub(crate) times: u32,
}

#[derive(Debug, Clone)]
pub enum Effect {
    /// Answers with this status and this message, and does nothing.
    Status(u16, String),
    /// Sends the client to this address, and does nothing.
    Redirect(String),
    /// Never answers and does nothing.
    Silent,
    /// Does the work, then answers after the delay.
    Slow(Duration),
    /// Does the work, then never answers.
    Lost,
    /// Does the work, then answers with this status, as a proxy that waited too long.
    Hidden(u16),
}

impl Fault {
    /// `path` is a part of the path of the request, for example `/comment`.
    pub fn new(method: &'static str, path: impl Into<String>, effect: Effect) -> Self {
        Self { method, path: path.into(), effect, times: 1 }
    }

    pub fn times(mut self, times: u32) -> Self {
        self.times = times;
        self
    }

    pub(crate) fn matches(&self, method: &str, path: &str) -> bool {
        self.times > 0 && self.method == method && path.contains(&self.path)
    }
}
