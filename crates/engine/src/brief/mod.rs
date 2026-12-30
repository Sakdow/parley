//! What Claude must know about the subject of a conversation: the pull request of a review or the ticket of a work. It
//! goes before the first message, and again when the subject changed since Claude read it. A part that the app cannot
//! read is named with its reason, so Claude never takes it for an empty one.

mod pull;
mod reads;
mod ticket;

pub use pull::{pass, place, read_review};
pub use reads::{attached, attached_before, forget, forget_from, keep};
pub use ticket::read_ticket;

use crate::Shared;
use protocol::*;
use std::time::Duration;

/// How long the forge can hold a question of the user. A pass has no limit of its own, because it needs all the parts.
const QUESTION: Duration = Duration::from_secs(10);

/// What the engine learns before it writes a message.
#[derive(Default)]
pub struct Moment {
    /// Claude Code lost the conversation.
    pub recap: bool,
    /// The user waits for an answer, so a slow forge leaves its part out.
    pub question: bool,
    /// Why the app could not read the pull request again.
    pub old: Option<Refusal>,
    /// Why the current folder does not have the files of the pull request.
    pub no_folder: Option<Refusal>,
    /// What Claude knows of the subject after the messages that it has and did not read yet.
    pub on_its_way: Option<String>,
}

impl Moment {
    /// What the forge answers, in the time that the message can wait.
    pub async fn soon<T>(&self, read: impl Future<Output = Result<T, Refusal>>) -> Result<T, Refusal> {
        if !self.question {
            return read.await;
        }
        let late = |_| Err(Refusal::new(RefusalCode::Offline, "the forge did not answer in ten seconds"));
        tokio::time::timeout(QUESTION, read).await.unwrap_or_else(late)
    }
}

/// A text for Claude, and the state of the subject that Claude knows after it. `None` when nothing changes.
#[derive(Default)]
pub struct Brief {
    pub text: String,
    pub read: Option<String>,
}

/// The parts that the app could not read, each one with its reason.
#[derive(Default)]
struct Unread(Vec<(String, String)>);

impl Unread {
    fn add(&mut self, part: impl Into<String>, refusal: &Refusal) {
        let part = part.into();
        tracing::info!(%refusal, part, "a brief leaves without a part");
        self.0.push((part, refusal.detail.trim_end_matches('.').to_string() + "."));
    }

    fn keep<T>(&mut self, part: &str, read: Result<T, Refusal>) -> Option<T> {
        read.map_err(|refusal| self.add(part, &refusal)).ok()
    }

    fn lines(&self) -> String {
        self.0.iter().map(|(part, why)| format!("- {part}: {why}")).collect::<Vec<_>>().join("\n")
    }
}

/// What goes before the message of a turn.
pub async fn before(engine: &Shared, thread: &Thread, turn: &Turn, moment: &Moment) -> Result<Brief, Refusal> {
    let fresh = moment.recap || thread.session.is_none();
    match (thread.reviewed(), &turn.origin) {
        // The message of a pass has the pull request itself.
        (_, Origin::Review { .. }) => Ok(Brief::default()),
        (Some(pull), _) => pull::before(engine, thread, (pull, turn), fresh, moment).await,
        (None, _) => ticket::before(engine, thread, turn, fresh, moment).await,
    }
}
