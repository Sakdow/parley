//! A new version that the engine put beside this one. The next launch opens it, and a restart opens it now. The
//! window says it once, and keeps a mark in the top bar until the restart.
//!
//! A new version that did not start: the launcher opened this one again. The window says it until the user closes
//! the message, and Settings, About offers to try the version again.

use crate::client::{Ask as _, News};
use gpui_kit::{Action, Global};
use protocol::Command;
use std::{
    process::Stdio,
    time::{Duration, Instant},
};
use ui::prelude::*;

/// How often the window looks at the link of the installation, which the engine moves. It costs almost nothing.
const LOOK: Duration = Duration::from_secs(15);
/// A new window that does not draw lets this one go after this time.
const OPENING: Duration = Duration::from_secs(10);
const OPENING_LOOK: Duration = Duration::from_millis(50);

/// Opens the new version, then closes this one once the new window is on the screen. The new window takes the data
/// when the engine ends its work. While Claude works, this window stays until the end of the work, or interrupts it with
/// `now`.
#[derive(Clone, Debug, PartialEq, Default, Action)]
#[action(namespace = update, no_json)]
pub struct Restart {
    pub now: bool,
}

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
    restarting: bool,
    /// The restart that waits for the end of the work of Claude.
    waiting: Option<Subscription>,
    /// The user asked for the message of this restart, so it comes before the decisions.
    pub raised: bool,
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
        (self.later, self.raised) = (false, !self.raised);
        cx.notify();
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// Restarts when Claude does not work any more, unless the user cancels.
    pub fn wait_for_claude(&mut self, cx: &mut Context<Self>) {
        self.waiting = Some(cx.subscribe(&cx.client(), |this, _, news, cx| {
            if !matches!(news, News::Live(_)) && this.is_waiting() && !cx.replica().is_working() {
                this.cancel(cx);
                cx.defer(ask_restart);
            }
        }));
        (self.later, self.raised) = (false, false);
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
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
    pub fn pretend_restarting(&mut self, cx: &mut Context<Self>) {
        self.restarting = true;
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
        restarting: false,
        waiting: None,
        raised: false,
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

/// The restart goes through a window, which asks first if a text is not saved.
fn ask_restart(cx: &mut App) {
    if let Some(window) = cx.active_window().or_else(|| cx.windows().into_iter().next()) {
        let _ = window.update(cx, |_, window, cx| window.dispatch_action(Box::new(Restart::default()), cx));
    }
}

/// Opens the new version, then closes this app once the new window is on the screen, or after `OPENING`. With no
/// window of the app in between, the dock of the desktop can lose the icon of the app. With `now`, the engine stops
/// Claude and does not end its work.
pub fn restart(now: bool, cx: &mut App) {
    let update = entity(cx);
    if update.read(cx).restarting {
        return;
    }
    update.update(cx, |this, _| (this.restarting, this.waiting) = (true, None));
    let executor = cx.background_executor().clone();
    let started = cx.background_executor().spawn(async move {
        // A copy out of an installation has no other version to open.
        if ::link::Install::here().is_none() {
            return false;
        }
        let opening = ::link::Opening::new(&::link::state_folder())
            .inspect_err(|error| tracing::warn!(%error, "this window goes before the new one is on the screen"))
            .ok();
        if !open_new(opening.as_ref()) {
            return false;
        }
        let start = Instant::now();
        while opening.as_ref().is_some_and(|opening| !opening.done()) && start.elapsed() < OPENING {
            executor.timer(OPENING_LOOK).await;
        }
        true
    });
    cx.spawn(async move |cx| {
        let started = started.await;
        cx.update(|cx| match started {
            true => {
                if now {
                    cx.client().update(cx, |client, cx| client.interrupt(cx));
                }
                crate::shell::leave(cx);
            }
            false => update.update(cx, |this, _| this.restarting = false),
        });
    })
    .detach();
}

/// The new window starts, and this one waits for it.
pub fn restarting(cx: &App) -> bool {
    cx.try_global::<Handle>().is_some_and(|Handle(update)| update.read(cx).restarting)
}

/// Starts the window of the version that the next launch opens. It removes `opening` once it is on the screen.
/// `false` if it did not start.
pub fn open_new(opening: Option<&::link::Opening>) -> bool {
    let Some(install) = ::link::Install::here() else { return false };
    let Some(version) = install.current() else { return false };
    // rules: allow(frame) it runs in the background, or before the first frame of a version that goes back
    let mut command = std::process::Command::new(install.version(&version).join("window"));
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // These name the launch of this window by the desktop, which is over. The new window is not that launch.
    for name in
        ["DESKTOP_STARTUP_ID", "XDG_ACTIVATION_TOKEN", "GIO_LAUNCHED_DESKTOP_FILE", "GIO_LAUNCHED_DESKTOP_FILE_PID"]
    {
        command.env_remove(name);
    }
    if let Some(opening) = opening {
        opening.tell(&mut command);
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
