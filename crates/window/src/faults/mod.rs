//! The errors of the app, and the corrections that Claude proposes.

mod correction;
mod detail;
mod facts;
mod fixed;
pub mod link;
mod list;

use crate::{
    client::{Ask as _, News},
    go::{self, Go, Target, Then},
};
use detail::Detail;
use facts::{Entry, Watch};
use fixed::Fixed;
use gpui_kit::TestSupportExt as _;
use protocol::{Answer, Command, DecisionKind, Fault, FaultId, RepoId, ThreadId, replica::Touch};
use std::time::Duration;
use ui::{Design, prelude::*};

/// Before this time, an empty page says nothing.
const PATIENCE: Duration = Duration::from_millis(300);
const COPIED: Duration = Duration::from_secs(2);

pub struct FaultsPage {
    entries: Vec<Entry>,
    list: ListState,
    /// The error that the user reads. The page opens on the first one.
    open: Option<Detail>,
    watch: Watch,
    fixed: Fixed,
    settled: bool,
    /// The page is on the screen, so the user reads the open error.
    is_shown: bool,
    copied: bool,
    focus: FocusHandle,
    _watch: [Subscription; 2],
}

impl FaultsPage {
    pub fn new(_: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let watch = [
                cx.subscribe(&client, |this: &mut Self, _, news, cx| match news {
                    News::Loaded => {
                        this.settled = true;
                        this.follow_fixed(true, cx);
                        this.refresh(cx);
                    }
                    News::Touch(Touch::Shell) => {
                        this.follow_fixed(false, cx);
                        this.refresh(cx);
                    }
                    _ => {}
                }),
                cx.observe_global::<Design>(|this: &mut Self, cx| this.color(cx)),
            ];
            let mut this = Self {
                entries: Vec::new(),
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                open: None,
                watch: Watch::Off,
                fixed: Fixed::default(),
                settled: !cx.replica().threads.is_empty(),
                is_shown: false,
                copied: false,
                focus: cx.focus_handle(),
                _watch: watch,
            };
            this.follow_fixed(true, cx);
            this.refresh(cx);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PATIENCE).await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.settled = true;
                    cx.notify();
                });
            })
            .detach();
            this
        })
    }

    /// Shows an error. `None` keeps the one that is open.
    pub fn select(&mut self, fault: Option<FaultId>, cx: &mut Context<Self>) {
        let Some(open) = fault.and_then(|id| cx.replica().faults.get(&id).map(Detail::new)) else { return };
        self.copied = false;
        let is_it = |entry: &Entry| matches!(entry, Entry::Fault(id) if *id == open.id);
        if let Some(at) = self.entries.iter().position(is_it) {
            // The name of the first group comes back with its first error.
            self.list.scroll_to_reveal_item(if at == 1 { 0 } else { at });
        }
        self.open = Some(open);
        self.seen(cx);
        self.color(cx);
        cx.notify();
    }

    /// The page comes on the screen or leaves it.
    pub fn show(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        // The error that the page opens for comes after this call.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.seen(cx));
        });
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let replica = cx.replica();
        let faults = replica.faults_by_weight();
        let entries = facts::entries(&faults);
        self.watch = Watch::new(replica.settings.maintainer.as_ref(), &faults, cx.now());
        let open = self.open.as_ref().and_then(|open| replica.faults.get(&open.id).cloned());
        crate::lines::put(&self.list, &mut self.entries, entries);
        match open {
            Some(fault) => {
                if self.open.as_mut().is_some_and(|open| open.update(&fault)) {
                    self.color(cx);
                }
                self.seen(cx);
            }
            None => {
                self.open = None;
                let first = self.ids().next().cloned();
                self.select(first, cx);
            }
        }
        cx.notify();
    }

    /// The user reads the correction, so its notification has nothing more to say.
    fn seen(&self, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref().filter(|_| self.is_shown) else { return };
        let is_it = |kind: &DecisionKind| matches!(kind, DecisionKind::FaultStudied { fault } if *fault == open.id);
        let decisions = cx.replica().decisions.values();
        let ids: Vec<_> =
            decisions.filter(|known| known.is_open() && is_it(&known.kind)).map(|d| d.id.clone()).collect();
        for decision in ids {
            cx.command(Command::Decide { decision, answer: Answer::Dismiss });
        }
    }

    /// The colors of the correction come from the background, so the text shows before.
    fn color(&mut self, cx: &mut Context<Self>) {
        let design = Design::global(cx);
        let dark = design.look.dark;
        let Some(open) = self.open.as_mut().filter(|open| open.needs_colors(dark)) else { return };
        let (id, theme, files) = (open.id.clone(), design.syntax.clone(), open.files.clone());
        let colored = cx.background_spawn(async move { correction::colors(&files, &theme) });
        cx.spawn(async move |this, cx| {
            let colors = colored.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(open) = this.open.as_mut().filter(|open| open.id == id) {
                    open.set_colors(&colors, dark);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The repository of the source, if a session is linked to it.
    fn repo(&self, cx: &App) -> Option<RepoId> {
        cx.replica().settings.maintainer.as_ref().and_then(|maintainer| maintainer.repo.clone())
    }

    fn ids(&self) -> impl Iterator<Item = &FaultId> {
        self.entries.iter().filter_map(|entry| if let Entry::Fault(id) = entry { Some(id) } else { None })
    }

    /// The error after or before the open one, in the order of the list.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let at = self.ids().position(|id| *id == open.id).and_then(|at| at.checked_add_signed(by));
        let next = at.and_then(|at| self.ids().nth(at)).cloned();
        self.select(next, cx);
    }

    fn pressed(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "up" => self.step(-1, cx),
            "down" => self.step(1, cx),
            "pagedown" => self.scroll_by(400.),
            "pageup" => self.scroll_by(-400.),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn scroll_by(&self, by: f32) {
        if let Some(open) = &self.open {
            open.scroll_by(by);
        }
    }

    fn study(&self, fault: &FaultId, cx: &mut Context<Self>) {
        cx.command(Command::StudyFault { fault: fault.clone() });
    }

    fn ignore(&self, fault: &Fault, ignored: bool, window: &mut Window, cx: &mut Context<Self>) {
        cx.command(Command::IgnoreFault { fault: fault.id.clone(), ignored });
        let back = Command::IgnoreFault { fault: fault.id.clone(), ignored: !ignored };
        let said = if ignored { "Error ignored" } else { "Error back in its group" };
        self.say(said, ignored.then(|| ("Undo", Then::send(back))), window, cx);
    }

    /// The user says where the error comes from. The next study keeps it.
    fn sort(&self, fault: &Fault, app: bool, window: &mut Window, cx: &mut Context<Self>) {
        cx.command(Command::ClassifyFault { fault: fault.id.clone(), app });
        let said = if app { "Moved to the errors of the app" } else { "Moved to the closed errors" };
        self.say(said, None, window, cx);
    }

    fn refuse(&self, fault: &FaultId, window: &mut Window, cx: &mut Context<Self>) {
        cx.command(Command::RefuseFix { fault: fault.clone() });
        self.say("Fix refused. The cause stays.", None, window, cx);
    }

    /// The button that speaks goes away with its state, and an action without a focus goes nowhere.
    fn say(&self, text: &'static str, then: Option<(&'static str, Then)>, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
        go::tell(text, then, window, cx);
    }

    fn mark_fixed(&self, fault: &FaultId, fixed: bool, cx: &mut Context<Self>) {
        cx.command(Command::MarkFaultFixed { fault: fault.clone(), fixed });
    }

    /// The correction goes in a thread of its own, and the user watches it there.
    fn fix(&self, fault: &FaultId, window: &mut Window, cx: &mut Context<Self>) {
        // The button goes away before the answer, and an action without a focus goes nowhere.
        self.focus.focus(window, cx);
        let thread = ThreadId::new();
        let sent = cx.command_result(Command::FixFault { fault: fault.clone(), thread: thread.clone() });
        cx.spawn_in(window, async move |this, cx| {
            if sent.await.is_ok() {
                let _ = this.update_in(cx, |_, window, cx| {
                    window.dispatch_action(Box::new(Go(Target::Thread(thread))), cx);
                });
            }
        })
        .detach();
    }

    fn resume(&self, cx: &mut Context<Self>) {
        let mut settings = cx.settings().clone();
        if let Some(maintainer) = &mut settings.maintainer {
            maintainer.on = true;
            cx.command(Command::UpdateSettings(settings.into()));
        }
    }

    fn copy(&mut self, fault: &Fault, cx: &mut Context<Self>) {
        let text = facts::markdown(fault, cx.now(), cx.zone());
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Focusable for FaultsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FaultsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.faults").entered();
        self.burst_fixed(window, cx);
        let fault = self.open.as_ref().and_then(|open| cx.replica().faults.get(&open.id).cloned());
        let open = match fault {
            Some(fault) => self.detail(&fault, cx),
            None => self.settled.then(|| {
                let detail = "The next error of the app shows here.";
                let empty = Empty::calm("No errors", detail);
                fault_blank(empty).id("no-fault").test_support().into_any_element()
            }),
        };
        fault_page(self.errors(cx), open, cx)
            .id("faults-page")
            .role(accesskit::Role::Main)
            .aria_label("App errors")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::pressed))
    }
}
