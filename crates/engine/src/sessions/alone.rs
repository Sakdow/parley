//! Short sessions that belong to no thread: a question of the app, the limits of the plan and the state of Claude Code.

use super::launch;
use crate::{Shared, failed};
use claude::{Event, Session};
use protocol::*;
use std::time::Duration;

const ANSWER_WAIT: Duration = Duration::from_secs(120);
const LIMITS_AGE: Duration = Duration::from_secs(60);

/// Asks one question and gives the text of the answer.
#[tracing::instrument(name = "session.ask", skip_all)]
pub async fn ask(engine: &Shared, text: &str) -> Result<String, Refusal> {
    engine.known.claude_checked().await;
    let (session, mut events) = Session::start(launch::alone(engine)?).map_err(failed)?;
    session.send(text, &[]).map_err(failed)?;
    let read = async {
        let mut answer = String::new();
        while let Some(event) = events.recv().await {
            match event {
                Event::Text { text, parent: None } => answer.push_str(&text),
                Event::TurnEnd(end) => return end.error.map_or(Ok(answer), Err),
                Event::Exited(exited) => return Err(exited.stderr),
                _ => {}
            }
        }
        Err(String::new())
    };
    let answer = tokio::time::timeout(ANSWER_WAIT, read).await;
    session.close().await;
    let failure = |detail: &str| Refusal::new(RefusalCode::Failed, format!("Claude did not answer. {detail}"));
    match answer {
        Ok(Ok(text)) if !text.trim().is_empty() => Ok(text.trim().to_string()),
        Ok(Ok(_)) => Err(failure("")),
        Ok(Err(error)) => Err(failure(&error)),
        Err(_) => Err(failure("It took too long")),
    }
}

/// The limits of the plan. The model is not called.
#[tracing::instrument(name = "session.limits", skip_all)]
pub async fn limits(engine: &Shared) -> Result<Limits, Refusal> {
    let limits = match engine.sessions.limits().await {
        Some(limits) => limits,
        None => {
            engine.known.claude_checked().await;
            let (session, _events) = Session::start(launch::alone(engine)?).map_err(failed)?;
            let limits = session.limits().await;
            session.close().await;
            limits.map_err(failed)?
        }
    };
    engine.show_limits(limits);
    engine.known.limits().ok_or_else(|| Refusal::new(RefusalCode::Failed, "no limit is known"))
}

/// Reads the limits when a window is open and the last ones are older than the settings say. Claude Code that runs in
/// another place uses the same plan, so the gauges change without a turn of the app.
pub async fn keep_limits(engine: Shared) {
    let mins = engine.state().settings.claude.limits_mins;
    let age = Duration::from_secs(u64::from(mins) * 60);
    let old = engine.known.limits().is_none_or(|limits| Timestamp::now() - age > limits.at);
    let first = engine.known.limits().is_none();
    if mins == 0 || !old || (engine.hub.windows() == 0 && !first) {
        return;
    }
    if let Err(refusal) = limits(&engine).await {
        tracing::warn!(%refusal, "the gauges of the plan were not read");
    }
}

/// Reads the limits after a turn, if the last ones are old. It uses a process that runs.
pub async fn refresh_limits(engine: Shared) {
    let old = engine.known.limits().is_none_or(|limits| Timestamp::now() - LIMITS_AGE > limits.at);
    if old && let Some(limits) = engine.sessions.limits().await {
        engine.show_limits(limits);
    }
}

/// Looks for Claude Code and tells the windows if something changed.
pub async fn check(engine: &Shared) {
    let chosen = engine.state().settings.claude.binary.clone();
    let health = claude::find_binary(chosen.as_deref()).await;
    if engine.known.set_claude(health.clone()) {
        engine.live(Live::Claude(health));
    }
}
