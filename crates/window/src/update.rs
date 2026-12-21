//! A new version that the engine put beside this one. The next launch opens it, and a restart opens it now. The
//! window says it once, and keeps a mark in the top bar until the restart.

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
            let now = cx.background_executor().spawn(async { ready() }).await;
            let _ = this.update(cx, |this, cx| {
                this.asking = None;
                this.looked = match done {
                    Err(refusal) => Some(Looked::Failed(refusal.detail.into())),
                    Ok(()) => now.is_none().then_some(Looked::Latest),
                };
                this.ready = now.or(this.ready.take());
                this.later = false;
                cx.notify();
            });
        }));
        cx.notify();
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
}

/// The same copy for all the windows.
pub fn entity(cx: &mut App) -> Entity<Update> {
    if let Some(Handle(update)) = cx.try_global::<Handle>() {
        return update.clone();
    }
    let update = cx.new(|cx| Update {
        ready: None,
        later: false,
        installed: !::link::dev_build() && ::link::Install::here().is_some(),
        looked: None,
        asking: None,
        _look: cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                let now = cx.background_executor().spawn(async { ready() }).await;
                let changed = this.update(cx, |this: &mut Update, cx| {
                    if this.ready != now {
                        this.ready = now;
                        cx.notify();
                    }
                });
                if changed.is_err() {
                    return;
                }
            }
        }),
    });
    cx.set_global(Handle(update.clone()));
    update
}

/// A build for development never updates itself.
fn ready() -> Option<String> {
    if ::link::dev_build() {
        return None;
    }
    let next = ::link::Install::here()?.current()?;
    (next != ::link::BUILD).then_some(next)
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
