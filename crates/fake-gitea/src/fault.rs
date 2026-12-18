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
    /// Answers with this status and does nothing.
    Status(u16, String),
    /// Never answers and does nothing.
    Silent,
    /// Does the work, then never answers.
    Lost,
    /// Saves this number of comments in a pending review, then answers 500. Gitea does not write a review in one
    /// transaction, so a real failure leaves the same trace.
    Half(usize),
    /// Saves this number of comments in a pending review and publishes the rest after the delay. Never answers.
    Slow(usize, Duration),
}

impl Fault {
    /// `path` is a part of the path of the request, for example `/reviews`.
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
