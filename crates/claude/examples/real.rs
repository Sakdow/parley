//! Plays a short conversation with the installed Claude Code, to check a new version. It uses the plan of the user.
//!
//! `cargo run -p claude --example real`

use anyhow::{Context, bail};
use claude::{Answer, Event, Launch, Session, find_binary};
use std::time::Duration;
use tokio::{sync::mpsc, time::timeout};

const WAIT: Duration = Duration::from_secs(60);

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let health = find_binary(None).await;
    println!("{health:?}");
    let dir = tempfile::tempdir()?;
    let binary = health.path.context("Claude Code is not installed")?;
    let launch = |session| Launch {
        binary: binary.clone(),
        cwd: dir.path().to_owned(),
        model: Some("haiku".into()),
        settings: serde_json::json!({"permissions": {"ask": ["Bash(touch *)"]}}),
        session,
        ..Launch::default()
    };
    let (session, mut events) = Session::start(launch(None))?;

    session.send("Run this exact Bash command: touch a.txt. Then say done.", &[], true)?;
    turn(&session, &mut events, |_| false).await?;
    anyhow::ensure!(dir.path().join("a.txt").exists(), "the allowed command did not run");
    session.send("Write the numbers from 1 to 200 in English words.", &[], true)?;
    turn(&session, &mut events, |event| matches!(event, Event::TextDelta { .. })).await?;
    let limits = session.limits().await?;
    println!("week: {:?}, context: {:?}", limits.week, session.context().await?.fill);
    session.close().await;
    show_rest(&mut events).await;

    let (session, mut events) = Session::start(launch(Some(session.id().to_owned())))?;
    session.send("Which file did you create? Give only its name.", &[], true)?;
    turn(&session, &mut events, |_| false).await?;
    session.close().await;
    show_rest(&mut events).await;
    Ok(())
}

/// Allows every permission. Stops the turn at the first event that `stop` accepts.
async fn turn(
    session: &Session,
    events: &mut mpsc::Receiver<Event>,
    stop: impl Fn(&Event) -> bool,
) -> anyhow::Result<()> {
    let mut stopped = false;
    loop {
        let event = timeout(WAIT, events.recv()).await.context("nothing came")?.context("the session ended")?;
        show(&event);
        if !stopped && stop(&event) {
            stopped = true;
            println!("stop: {:?}", session.interrupt().await?);
        }
        match event {
            Event::Permission(asked) => session.answer_permission(&asked.id, Answer::allow())?,
            Event::TurnEnd(end) if end.interrupted == stopped && end.error.is_none() => return Ok(()),
            Event::TurnEnd(end) => bail!("the turn ended badly: {end:?}"),
            Event::Unknown { kind, .. } => bail!("the message {kind} is not known"),
            _ => {}
        }
    }
}

async fn show_rest(events: &mut mpsc::Receiver<Event>) {
    while let Some(event) = events.recv().await {
        show(&event);
    }
}

fn show(event: &Event) {
    let text = format!("{event:?}");
    println!("{}", text.chars().take(160).collect::<String>());
}
