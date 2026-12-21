//! A new version that the engine put beside this one. The next launch opens it, and a restart opens it now. The
//! window says it once, and keeps a mark in the top bar until the restart.
//!
//! A new version that did not start: the launcher opened this one again. The window says it until the user closes
//! the message, and Settings, About offers to try the version again.

use crate::client::Ask as _;
use gpui_kit::{Action, Global};
use protocol::Command;
use std::{process::Stdio, time::Duration};
use ui::prelude::*;

/// The engine looks for a version every few hours. A look at the link of the installation costs almost nothing.
const LOOK: Duration = Duration::from_secs(15);

/// Opens the new version, then closes this one. The new window takes the data when the engine ends its work.
#[derive(Clone, Debug, PartialEq, Default, Action)]
#[action(namespace = update, no_json)]
pub struct Restart;

pub struct Update {
    /// The version that the next launch opens, when it is not this one.
    pub ready: Option<String>,
    /// The version that did not start, until the user closes its message.
    pub undone: Option<String>,
    /// The version that did not start, which the updates skip.
    pub skipped: Option<String>,
    /// The user closed the message. The mark of the top bar stays.
    pub later: bool,
    /// An installed release, which can look for its next version.
    pub installed: bool,
    /// The answer of the last look that the user asked for.
    pub looked: Option<Looked>,
    asking: Option<Task<()>>,
    _look: Task<()>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Looked {
    Latest,
    Failed(SharedString),
}

struct Handle(Entity<Update>);

impl Global for Handle {}

impl Update {
    pub fn later(&mut self, cx: &mut Context<Self>) {
        self.later = true;
        cx.notify();
    }

    pub fn again(&mut self, cx: &mut Context<Self>) {
        self.later = false;
        cx.notify();
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Asks the engine to look now. A new version then shows its message at once.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        let done = cx.command_result(Command::CheckUpdate);
        self.looked = None;
        self.asking = Some(cx.spawn(async move |this, cx| {
            let done = done.await;
            let seen = cx.background_executor().spawn(async { see() }).await;
            let _ = this.update(cx, |this, cx| {
                this.asking = None;
                this.looked = match done {
                    Err(refusal) => Some(Looked::Failed(refusal.detail.into())),
                    Ok(()) => seen.ready.is_none().then_some(Looked::Latest),
                };
                this.ready = seen.ready.or(this.ready.take());
                this.skipped = seen.skipped;
                this.later = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The user read that the update did not start. The message does not come back.
    pub fn told(&mut self, cx: &mut Context<Self>) {
        self.undone = None;
        cx.background_executor()
            .spawn(async {
                if let Some(install) = ::link::Install::here()
                    && let Err(error) = install.told()
                {
                    tracing::warn!(%error, "the next start says again that the update did not start");
                }
            })
            .detach();
        cx.notify();
    }

    /// The updates take the version that did not start again, and look for it now.
    pub fn try_again(&mut self, cx: &mut Context<Self>) {
        self.skipped = None;
        let cleared = cx.background_executor().spawn(async {
            if let Some(install) = ::link::Install::here()
                && let Err(error) = install.try_again()
            {
                tracing::warn!(%error, "the updates still skip the version that did not start");
            }
        });
        // The engine looks after the file is gone, or it skips the version again.
        cx.spawn(async move |this, cx| {
            cleared.await;
            let _ = this.update(cx, |this, cx| this.ask(cx));
        })
        .detach();
        cx.notify();
    }

    fn apply(&mut self, seen: Seen, cx: &mut Context<Self>) {
        let Seen { ready, undone, skipped } = seen;
        if (&self.ready, &self.undone, &self.skipped) != (&ready, &undone, &skipped) {
            (self.ready, self.undone, self.skipped) = (ready, undone, skipped);
            cx.notify();
        }
    }

    #[cfg(feature = "stage")]
    pub fn pretend(&mut self, version: &str, cx: &mut Context<Self>) {
        self.ready = Some(version.to_string());
        cx.notify();
    }

    #[cfg(feature = "stage")]
    pub fn pretend_installed(&mut self, cx: &mut Context<Self>) {
        self.installed = true;
        cx.notify();
    }

    #[cfg(feature = "stage")]
    pub fn pretend_undone(&mut self, version: &str, cx: &mut Context<Self>) {
        self.installed = true;
        self.undone = Some(version.to_string());
        self.skipped = Some(version.to_string());
        cx.notify();
    }
}

/// What the files of the installation say.
#[derive(Default)]
struct Seen {
    ready: Option<String>,
    undone: Option<String>,
    skipped: Option<String>,
}

/// The same copy for all the windows.
pub fn entity(cx: &mut App) -> Entity<Update> {
    if let Some(Handle(update)) = cx.try_global::<Handle>() {
        return update.clone();
    }
    let installed = !::link::dev_build() && ::link::Install::here().is_some();
    let update = cx.new(|cx| Update {
        ready: None,
        undone: None,
        skipped: None,
        later: false,
        installed,
        looked: None,
        asking: None,
        _look: cx.spawn(async move |this, cx| {
            // A copy out of an installation has no files to look at.
            if !installed {
                return;
            }
            loop {
                let seen = cx.background_executor().spawn(async { see() }).await;
                if this.update(cx, |this: &mut Update, cx| this.apply(seen, cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK).await;
            }
        }),
    });
    cx.set_global(Handle(update.clone()));
    update
}

/// A build for development never updates itself.
fn see() -> Seen {
    let Some(install) = ::link::Install::here().filter(|_| !::link::dev_build()) else { return Seen::default() };
    Seen {
        ready: install.current().filter(|next| next != ::link::BUILD),
        undone: install.undone(),
        skipped: install.skipped(),
    }
}

/// Starts the window of the version that the next launch opens. `false` if it did not start.
pub fn open_new() -> bool {
    let Some(install) = ::link::Install::here() else { return false };
    let Some(version) = install.current() else { return false };
    // rules: allow(frame) a click on Restart starts the new window, then this window quits and draws no frame
    let mut command = std::process::Command::new(install.version(&version).join("window"));
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // These name the launch of this window by the desktop, which is over. The new window is not that launch.
    for name in
        ["DESKTOP_STARTUP_ID", "XDG_ACTIVATION_TOKEN", "GIO_LAUNCHED_DESKTOP_FILE", "GIO_LAUNCHED_DESKTOP_FILE_PID"]
    {
        command.env_remove(name);
    }
    // The new window outlives this one.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    match command.spawn() {
        Ok(_) => true,
        Err(error) => {
            tracing::error!(code = "window.restart", version, %error, "The new version of the app did not start");
            false
        }
    }
}
