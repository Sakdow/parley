use crate::{Error, Event, Launch, Session};
use std::time::Duration;

/// Why [`ask`] gives no text.
#[derive(Debug, thiserror::Error)]
pub enum Unanswered {
    #[error("{0:#}")]
    Start(anyhow::Error),
    #[error(transparent)]
    Send(#[from] Error),
    /// The error of the turn, or the last lines of the error output of the process.
    #[error("{0}")]
    Failed(String),
    #[error("The answer is empty")]
    Empty,
    #[error("It took too long")]
    Late,
}

/// Starts a session, sends `text` and gives the answer of the main conversation, trimmed. The session then ends.
#[tracing::instrument(skip_all)]
pub async fn ask(launch: Launch, text: &str, wait: Duration) -> Result<String, Unanswered> {
    let (session, mut events) = Session::start(launch).map_err(Unanswered::Start)?;
    let sent = session.send(text, &[], false);
    let read = async {
        sent?;
        let mut answer = String::new();
        while let Some(event) = events.recv().await {
            match event {
                Event::Text { text, parent: None } => answer.push_str(&text),
                Event::TurnEnd(end) => return end.error.map_or(Ok(answer), |error| Err(Unanswered::Failed(error))),
                Event::Exited(exited) => return Err(Unanswered::Failed(exited.stderr)),
                _ => {}
            }
        }
        Err(Unanswered::Failed(String::new()))
    };
    let answer = tokio::time::timeout(wait, read).await;
    session.close().await;
    let answer = answer.map_err(|_| Unanswered::Late)??;
    match answer.trim() {
        "" => Err(Unanswered::Empty),
        text => Ok(text.to_owned()),
    }
}
