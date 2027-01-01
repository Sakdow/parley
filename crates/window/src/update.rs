//! A new version of the app. The engine downloads it, checks it and puts it beside this one, and the top bar shows each
//! step beside the mark. Then one button restarts the app on it. The next launch opens it too.
//!
//! A new version that did not start: the launcher opened this one again. The window says it until the user closes
//! the message, and Settings, About offers to try the version again.

use crate::client::{Ask as _, Connection, News};
use gpui_kit::{Action, Global};
use protocol::{Command, UpdateState, UpdateStep, replica::Touch};
use std::{
    process::Stdio,
    time::{Duration, Instant},
};
use ui::{
    pixel::{COLORS, READS},
    prelude::*,
};

/// How often the window looks at the link of the installation, which the engine moves. It costs almost nothing.
const LOOK: Duration = Duration::from_secs(15);
/// A new window that does not draw lets this one go after this time.
const OPENING: Duration = Duration::from_secs(10);
const OPENING_LOOK: Duration = Duration::from_millis(50);
/// A download that ends still shows its last points.
const FILLS: f32 = 0.4;
/// A button that comes under the pointer of the user takes no click for this time.
const FRESH: Duration = Duration::from_millis(400);

/// What a restart does while Claude works.
pub const WAITS: &str = "Restarts when Claude is done";

/// Opens the new version, then closes this one once the new window is on the screen. The new window takes the data
/// when the engine ends its work. While Claude works, this window stays until the end of the work, or interrupts it with
/// `now`.
#[derive(Clone, Debug, PartialEq, Default, Action)]
#[action(namespace = update, no_json)]
pub struct Restart {
    pub now: bool,
}

/// What the top bar shows beside the mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The automatic updates are off, so the user starts the install.
    Offered(String),
    Running(String, UpdateStep),
    /// A restart opens it.
    Ready(String),
}

impl Shown {
    pub fn version(&self) -> &str {
        match self {
            Self::Offered(version) | Self::Running(version, _) | Self::Ready(version) => version,
        }
    }

    /// The place on the way of an install, and the seconds that the top bar gives to it. An offer is out of it.
    fn way(&self) -> Option<(u8, f32)> {
        Some(match self {
            Self::Offered(_) => return None,
            Self::Running(_, UpdateStep::Downloading { .. }) => (0, FILLS),
            Self::Running(_, UpdateStep::Checking) => (1, READS),
            Self::Running(_, UpdateStep::Installing) => (2, COLORS),
            Self::Ready(_) => (3, 0.),
        })
    }

    /// The next thing to show on the way to `end`. The check and the install of a small archive last less than their
    /// drawing, and none of them is passed over.
    fn towards(&self, end: Option<&Self>) -> Option<Self> {
        let end = end?;
        let (Some((here, _)), Some((there, _))) = (self.way(), end.way()) else { return Some(end.clone()) };
        if self.version() != end.version() || there <= here + 1 {
            return Some(end.clone());
        }
        let step = if here == 0 { UpdateStep::Checking } else { UpdateStep::Installing };
        Some(Self::Running(self.version().into(), step))
    }
}

pub struct Update {
    /// The version that the next launch opens, when it is not this one. The files of the installation say it.
    ready: Option<String>,
    /// The version that did not start, until the user closes its message.
    pub undone: Option<String>,
    /// The version that did not start, which the updates skip.
    pub skipped: Option<String>,
    /// An installed release, which can look for its next version.
    pub installed: bool,
    shown: Option<Shown>,
    /// When the top bar started to show it, without the parts of a download.
    since: Instant,
    /// The version that the user asked for, until the engine starts it.
    taking: Option<String>,
    restarting: bool,
    /// The restart that waits for the end of the work of Claude.
    waiting: Option<Subscription>,
    asking: Option<Task<()>>,
    next: Option<Task<()>>,
    _look: Task<()>,
    _news: Subscription,
}

struct Handle(Entity<Update>);

impl Global for Handle {}

impl Update {
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// Its button just came. A click that was meant for its neighbor must not start anything.
    pub fn is_fresh(&self, cx: &App) -> bool {
        cx.background_executor().now().duration_since(self.since) < FRESH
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
        cx.notify();
    }

    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.waiting = None;
        cx.notify();
    }

    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Asks the engine to look now. With the automatic updates, it also installs what it finds.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        self.send(Command::CheckUpdate, cx);
    }

    /// Installs the version that waits for the user.
    pub fn take(&mut self, cx: &mut Context<Self>) {
        self.taking = self.shown.as_ref().map(|shown| shown.version().to_string());
        self.send(Command::InstallUpdate, cx);
        self.follow(cx);
    }

    /// The page About says why it failed, so no notification comes.
    fn send(&mut self, command: Command, cx: &mut Context<Self>) {
        let done = cx.attempt(command);
        self.asking = Some(cx.spawn(async move |this, cx| {
            if let Err(refusal) = done.await {
                tracing::info!(%refusal, "the engine did not get a new version");
            }
            let seen = cx.background_executor().spawn(async { see() }).await;
            let _ = this.update(cx, |this, cx| {
                (this.asking, this.taking) = (None, None);
                this.apply(seen, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// What the engine and the files say now.
    fn known(&self, cx: &App) -> Option<Shown> {
        let client = cx.client();
        let client = client.read(cx);
        let taking =
            self.taking.clone().map(|version| Shown::Running(version, UpdateStep::Downloading { percent: None }));
        let offered = match &client.replica.update.state {
            // The engine that installed it is gone. The next one looks again.
            _ if client.connection == Connection::Lost => None,
            UpdateState::Running { version, step } => return Some(Shown::Running(version.clone(), *step)),
            UpdateState::Ready { version } => return Some(Shown::Ready(version.clone())),
            UpdateState::Offered { version } => Some(Shown::Offered(version.clone())),
            UpdateState::None => None,
        };
        taking.or_else(|| self.ready.clone().map(Shown::Ready)).or(offered)
    }

    /// Shows what the engine says, one step at a time.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let (known, now) = (self.known(cx), cx.background_executor().now());
        if known == self.shown {
            self.next = None;
            return;
        }
        let next = match &self.shown {
            Some(shown) if !motion::is_still(cx) => {
                let lasts = Duration::from_secs_f32(shown.way().map_or(0., |(_, seconds)| seconds));
                let left = lasts.saturating_sub(now.duration_since(self.since));
                let place = |shown: &Shown| shown.way().map(|(place, _)| place);
                let is_after = known.as_ref().is_some_and(|known| {
                    known.version() == shown.version() && place(known) > place(shown) && place(shown).is_some()
                });
                if is_after && !left.is_zero() {
                    return self.wait(left, cx);
                }
                shown.towards(known.as_ref())
            }
            _ => known.clone(),
        };
        let is_same_step = |one: &Option<Shown>, two: &Option<Shown>| {
            one.as_ref().and_then(Shown::way) == two.as_ref().and_then(Shown::way) && one.is_some() == two.is_some()
        };
        if !is_same_step(&self.shown, &next) {
            self.since = now;
        }
        self.shown = next;
        self.next = None;
        if self.shown != known {
            self.follow(cx);
        }
        cx.notify();
    }

    fn wait(&mut self, left: Duration, cx: &mut Context<Self>) {
        let timer = cx.background_executor().timer(left);
        self.next = Some(cx.spawn(async move |this, cx| {
            timer.await;
            let _ = this.update(cx, |this, cx| this.follow(cx));
        }));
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
            let _ = this.update(cx, |this, cx| this.send(Command::InstallUpdate, cx));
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
        self.follow(cx);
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
    let client = cx.client();
    let update = cx.new(|cx| Update {
        ready: None,
        undone: None,
        skipped: None,
        installed,
        shown: None,
        since: cx.background_executor().now(),
        taking: None,
        restarting: false,
        waiting: None,
        asking: None,
        next: None,
        _news: cx.subscribe(&client, |this: &mut Update, _, news, cx| {
            if let News::Loaded | News::Connection | News::Touch(Touch::Shell) = news {
                this.follow(cx);
            }
        }),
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
    update.update(cx, |update, cx| update.follow(cx));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_top_bar_passes_over_no_step_of_an_install() {
        let running = |step| Shown::Running("2".into(), step);
        let downloading = running(UpdateStep::Downloading { percent: Some(90) });
        let ready = Shown::Ready("2".into());
        let steps: Vec<Shown> = std::iter::successors(Some(downloading.clone()), |shown| shown.towards(Some(&ready)))
            .take_while(|shown| *shown != ready)
            .collect();
        assert_eq!(steps, [downloading.clone(), running(UpdateStep::Checking), running(UpdateStep::Installing)]);
    }

    #[test]
    fn a_failure_and_another_version_show_at_once() {
        let downloading = Shown::Running("3".into(), UpdateStep::Downloading { percent: Some(90) });
        assert_eq!(downloading.towards(None), None);
        for end in [Shown::Ready("2".into()), Shown::Offered("3".into())] {
            assert_eq!(downloading.towards(Some(&end)), Some(end));
        }
    }
}
