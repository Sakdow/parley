//! Short sessions that belong to no thread: a question of the app, the limits of the plan and the state of Claude Code.

use super::launch;
use crate::{Shared, failed, login};
use claude::{Event, Session, Unanswered};
use protocol::*;
use std::time::Duration;

const ANSWER_WAIT: Duration = Duration::from_secs(120);
const LIMITS_AGE: Duration = Duration::from_secs(60);
const MODELS_WAIT: Duration = Duration::from_secs(60);

/// Asks one question and gives the text of the answer.
#[tracing::instrument(name = "session.ask", skip_all)]
pub async fn ask(engine: &Shared, text: &str) -> Result<String, Refusal> {
    engine.known.claude_checked().await;
    let failure = |detail: &str| Refusal::new(RefusalCode::Failed, format!("Claude did not answer. {detail}"));
    claude::ask(launch::alone(engine)?, text, ANSWER_WAIT).await.map_err(|error| match error {
        Unanswered::Start(error) => failed(error),
        Unanswered::Send(error) => failed(error),
        Unanswered::Failed(detail) => {
            login::heard(engine, Some(&detail), false);
            failure(&detail)
        }
        Unanswered::Empty => failure(""),
        Unanswered::Late => failure("It took too long"),
    })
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
/// another place uses the same plan, so the gauges change without a turn of the app. The end of a limit makes them old
/// at once, and the credits that pay change all the time.
pub async fn keep_limits(engine: Shared) {
    let mins = engine.state().settings.claude.limits_mins;
    let age = Duration::from_secs(u64::from(mins) * 60);
    let now = Timestamp::now();
    let old = engine.known.limits().is_none_or(|limits| {
        let is_paid = matches!(limits.plan(now), LimitState::Paid(_));
        let age = if is_paid { age.min(LIMITS_AGE) } else { age };
        limits.is_old(now) || now - age > limits.at
    });
    let first = engine.known.limits().is_none();
    if mins == 0 || !old || (engine.hub.windows() == 0 && !first) {
        return;
    }
    if let Err(refusal) = limits(&engine).await {
        tracing::warn!(%refusal, "the gauges of the plan were not read");
    }
}

/// Reads the limits after a turn, if the last ones are old. It uses a process that runs. The turns do not say the
/// amount of the credits, and they do not always say that a limit ended.
pub async fn refresh_limits(engine: Shared) {
    let now = Timestamp::now();
    let old = |limits: Limits| limits.plan(now) != LimitState::Open || now - LIMITS_AGE > limits.at;
    if engine.known.limits().is_none_or(old)
        && let Some(limits) = engine.sessions.limits().await
    {
        engine.show_limits(limits);
    }
}

/// Looks for Claude Code and tells the windows if something changed. A Claude Code that the engine did not ask for
/// its models yet gives them in a short session, so the menus do not wait for the first thread.
pub async fn check(engine: &Shared) {
    let chosen = engine.state().settings.claude.binary.clone();
    let health = claude::find_binary(chosen.as_deref()).await;
    let ok = health.ok;
    if engine.known.set_claude(health) {
        engine.live(Live::Claude(engine.known.claude()));
    }
    if ok && !engine.known.models_are_current() {
        tokio::spawn(read_models(engine.clone()));
    }
}

/// The model is not called.
#[tracing::instrument(name = "session.models", skip_all)]
async fn read_models(engine: Shared) {
    let launch = launch::alone(&engine).map_err(|refusal| refusal.to_string());
    let (session, mut events) =
        match launch.and_then(|launch| Session::start(launch).map_err(|error| error.to_string())) {
            Ok(started) => started,
            Err(error) => {
                tracing::warn!(%error, "Claude Code did not start to give its models");
                return;
            }
        };
    let models = tokio::time::timeout(MODELS_WAIT, async {
        while let Some(event) = events.recv().await {
            if let Event::Started { models, .. } = event {
                return Some(models);
            }
        }
        None
    });
    let models = models.await.ok().flatten();
    session.close().await;
    match models {
        Some(models) => engine.show_models(models),
        None => tracing::warn!("Claude Code gave no model"),
    }
}
