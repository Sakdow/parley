//! The login of Claude Code: what the turns say about it, and the sign-in that the user asks for.

use crate::Shared;
use core_logic::Fact;
use protocol::{Live, Login, Refusal, RefusalCode, SIGNED_OUT, Timestamp};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tokio::task::AbortHandle;

#[derive(Default)]
pub struct SignIn(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    /// The first turn that failed for the login.
    out_since: Option<Timestamp>,
    running: Option<AbortHandle>,
}

impl SignIn {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn show(engine: &Shared, login: Login) {
    if engine.known.set_login(login) {
        engine.live(Live::Claude(engine.known.claude()));
    }
}

/// A turn ended with this error. `answered`: Claude said something in it, so its login works.
pub fn heard(engine: &Shared, error: Option<&str>, answered: bool) {
    match error {
        Some(SIGNED_OUT) => is_out(engine),
        None if answered => is_fine(engine),
        _ => {}
    }
}

fn is_out(engine: &Shared) {
    engine.sign_in.inner().out_since.get_or_insert_with(Timestamp::now);
    if engine.known.claude().login == Login::Fine {
        tracing::warn!("Claude Code has no login that works");
        show(engine, Login::Out);
    }
}

/// The user can sign in from a terminal too. While the browser waits, a turn of the old login can still end.
fn is_fine(engine: &Shared) {
    if !matches!(engine.known.claude().login, Login::Fine | Login::Waiting) {
        engine.sign_in.inner().out_since = None;
        show(engine, Login::Fine);
    }
}

/// Stops the program that waits for the browser.
fn end(engine: &Shared) {
    if let Some(running) = engine.sign_in.inner().running.take() {
        running.abort();
    }
}

pub fn cancel(engine: &Shared) {
    if engine.known.claude().login == Login::Waiting {
        end(engine);
        show(engine, Login::Out);
    }
}

/// Starts the sign-in. The windows follow it with `Live::Claude`.
pub fn sign_in(engine: &Shared) -> Result<(), Refusal> {
    let known = engine.known.claude();
    if known.login == Login::Waiting {
        return Ok(());
    }
    let missing = || Refusal::new(RefusalCode::ClaudeMissing, "Claude Code is not on this computer");
    let program = known.path.filter(|_| known.ok).ok_or_else(missing)?;
    show(engine, Login::Waiting);
    let mut env = engine.options.env.clone();
    env.extend(engine.state().settings.claude.env.clone());
    let shared = engine.clone();
    let mut inner = engine.sign_in.inner();
    let task = engine.tasks.spawn(async move {
        let signed = claude::sign_in(&program, &env).await;
        shared.sign_in.inner().running = None;
        match signed {
            Ok(()) => {
                show(&shared, Login::Fine);
                go_on(&shared).await;
            }
            Err(reason) => {
                tracing::warn!(reason, "the sign-in ended without a login");
                show(&shared, Login::Failed { reason });
            }
        }
    });
    inner.running = Some(task.abort_handle());
    Ok(())
}

/// The threads that stopped for the login start again.
async fn go_on(engine: &Shared) {
    let Some(since) = engine.sign_in.inner().out_since.take() else { return };
    if let Err(refusal) = engine.brain.told(Fact::SignedIn { since }).await {
        tracing::warn!(%refusal, "the threads do not go on after the sign-in");
    }
}
