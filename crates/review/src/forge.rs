use crate::{gitea::Gitea, token::Token};
use async_trait::async_trait;
use protocol::{Checks, DiffSide, FileDiff, Pull, RefusalCode, Timestamp, Verdict};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub type Result<T, E = ForgeError> = std::result::Result<T, E>;

/// The forge at this address. The app speaks to Gitea only, so the others need their own [`Forge`].
pub fn connect(base: &str, token: &Token) -> Result<Arc<dyn Forge>> {
    Ok(Arc::new(Gitea::new(base, token)?))
}

/// What the app asks of a forge. Reads try again by themselves, writes never do.
#[async_trait]
pub trait Forge: Send + Sync {
    /// The address of the forge, without the last slash. The ids of its pull requests start with it.
    fn base(&self) -> &str;
    /// The login of the user.
    async fn me(&self) -> Result<String>;
    async fn search(&self, list: List) -> Result<Vec<Listed>>;
    /// `remarks` is always 0 here. [`crate::watch::fetch`] counts them.
    async fn pull(&self, at: &PullAt) -> Result<Pull>;
    async fn diff(&self, at: &PullAt) -> Result<Vec<FileDiff>>;
    async fn reviews(&self, at: &PullAt) -> Result<Vec<RemoteReview>>;
    async fn review_remarks(&self, at: &PullAt, review: u64) -> Result<Vec<RemoteRemark>>;
    /// The messages of the conversation that are not on a line of code.
    async fn conversation(&self, at: &PullAt) -> Result<Vec<RemoteRemark>>;
    /// Adds a message to the conversation.
    async fn comment(&self, at: &PullAt, body: &str) -> Result<RemoteRemark>;
    async fn submit(&self, at: &PullAt, review: &NewReview) -> Result<RemoteReview>;
    async fn delete_review(&self, at: &PullAt, review: u64) -> Result<()>;
    /// Returns the open pull request between the same branches if there is one.
    async fn open(&self, slug: &str, pull: &NewPull) -> Result<Opened>;
    async fn checks(&self, slug: &str, sha: &str) -> Result<Checks>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    /// The open pull requests that wait for a review of the user or of a team of the user.
    Requested,
    /// The open pull requests that the user made.
    Mine,
}

/// A line of a search. The forge gives no commit here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub at: PullAt,
    pub updated_at: Timestamp,
}

/// Names a pull request on its forge.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PullAt {
    pub slug: String,
    pub number: u32,
}

impl PullAt {
    pub fn new(slug: impl Into<String>, number: u32) -> Self {
        Self { slug: slug.into(), number }
    }

    /// Slugs have no case on a forge.
    pub fn is(&self, pull: &Pull) -> bool {
        self.number == pull.number && self.slug.eq_ignore_ascii_case(&pull.slug)
    }
}

impl From<&Pull> for PullAt {
    fn from(pull: &Pull) -> Self {
        Self::new(&pull.slug, pull.number)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Comment,
    Approve,
    RequestChanges,
}

impl From<Verdict> for Event {
    fn from(verdict: Verdict) -> Self {
        match verdict {
            Verdict::Comment => Self::Comment,
            Verdict::Approve => Self::Approve,
            Verdict::RequestChanges => Self::RequestChanges,
        }
    }
}

impl From<Event> for Verdict {
    fn from(event: Event) -> Self {
        match event {
            Event::Comment => Self::Comment,
            Event::Approve => Self::Approve,
            Event::RequestChanges => Self::RequestChanges,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewReview {
    pub event: Event,
    pub body: String,
    /// The commit that the user read.
    pub commit: String,
    pub remarks: Vec<NewRemark>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewRemark {
    pub path: String,
    pub side: DiffSide,
    pub line: u32,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteReview {
    pub id: u64,
    pub author: String,
    pub state: RemoteState,
    pub body: String,
    pub commit: String,
    pub dismissed: bool,
    pub remarks: u32,
    pub at: Timestamp,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteState {
    /// Only its author sees it. The next review of this author publishes it.
    Pending,
    Published(Event),
    /// A request of review. Nobody wrote it yet.
    Asked,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteRemark {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub at: Timestamp,
    pub url: String,
    pub resolved: bool,
    /// The path, the side and the line. `None` in the conversation.
    pub place: Option<(String, DiffSide, u32)>,
    /// The decision of its review, for the text at the top of a review.
    pub verdict: Option<Event>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPull {
    pub title: String,
    pub body: String,
    pub head: String,
    pub base: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    pub pull: Pull,
    /// The pull request was there before the call. Its title and its text did not change.
    pub existed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgeError {
    #[error("The forge does not answer ({0}). Check the address and the network.")]
    Offline(String),
    /// Only for a write. The forge can have done the work.
    #[error("The forge did not confirm the request ({0}). Check the pull request before you try again.")]
    Unsure(String),
    #[error("The forge refused the token. Enter a new token in the settings.")]
    Unauthorized,
    #[error("The token does not permit this. It needs the rights read:user, read:issue and write:repository. {0}")]
    Forbidden(String),
    #[error("The forge has no such repository or pull request, or the token cannot read it.")]
    NotFound,
    #[error("The forge refused the request: {0}")]
    Refused(String),
    #[error("The repository moved to another address. Open the pull request again with its new link.")]
    Moved,
    #[error("The forge failed with status {0}. Try again later.")]
    Broken(u16),
    #[error("The answer of the forge is too large to read.")]
    TooLarge,
    #[error("The answer of the forge is not readable ({0}). Check its address and its version.")]
    Unreadable(String),
    #[error("{0}")]
    Invalid(String),
}

impl ForgeError {
    pub fn code(&self) -> RefusalCode {
        match self {
            Self::Offline(_) | Self::Unsure(_) => RefusalCode::Offline,
            Self::Unauthorized | Self::Forbidden(_) => RefusalCode::NotConfigured,
            Self::NotFound | Self::Moved => RefusalCode::NotFound,
            Self::Invalid(_) => RefusalCode::Invalid,
            _ => RefusalCode::Failed,
        }
    }
}
