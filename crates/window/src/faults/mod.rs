//! The errors of the app, and the corrections that Claude proposes.

mod correction;
mod detail;
mod facts;
pub mod link;
mod list;
mod verdict;

use crate::{
    client::{Ask as _, News},
    go::{Close, Go, Target},
};
use detail::Detail;
use facts::{Entry, Group, Watch};
use protocol::{Answer, Command, DecisionKind, Fault, FaultId, RepoId, ThreadId, replica::Touch};
use std::time::Duration;
use ui::{Design, prelude::*};

/// Before this time, an empty page says nothing.
const PATIENCE: Duration = Duration::from_millis(300);
const COPIED: Duration = Duration::from_secs(2);

pub struct FaultsPage {
    entries: Vec<Entry>,
    list: ListState,
    /// The line that the arrows move.
    picked: Option<FaultId>,
    /// The error that fills the page. Without it, the page is the list.
    open: Option<Detail>,
    /// The closed groups that the user opens.
    unfolded: Vec<Group>,
    watch: Watch,
    settled: bool,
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
                        this.refresh(cx);
                    }
                    News::Touch(Touch::Shell) => this.refresh(cx),
                    _ => {}
                }),
                cx.observe_global::<Design>(|this: &mut Self, cx| this.color(cx)),
            ];
            let mut this = Self {
                entries: Vec::new(),
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                picked: None,
                open: None,
                unfolded: Vec::new(),
                watch: Watch::Off,
                settled: !cx.replica().threads.is_empty(),
                copied: false,
                focus: cx.focus_handle(),
                _watch: watch,
            };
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

    /// Opens an error, or goes back to the list.
    pub fn select(&mut self, fault: Option<FaultId>, cx: &mut Context<Self>) {
        self.copied = false;
        self.open = fault.clone().and_then(|id| cx.replica().faults.get(&id).map(Detail::new));
        if self.open.is_some() {
            self.picked = fault;
            self.seen(cx);
            self.color(cx);
        }
        cx.notify();
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let replica = cx.replica();
        let faults = replica.faults_by_weight();
        let entries = facts::entries(&faults, &self.unfolded);
        self.watch = Watch::new(replica.settings.maintainer.as_ref(), &faults, cx.now());
        let open = self.open.as_ref().map(|open| replica.faults.get(&open.id).cloned());
        if self.entries != entries {
            let top = self.list.logical_scroll_top();
            self.list.reset(entries.len());
            self.list.scroll_to(top);
            self.entries = entries;
        }
        match open {
            Some(Some(fault)) => {
                if self.open.as_mut().is_some_and(|open| open.update(&fault)) {
                    self.color(cx);
                }
                self.seen(cx);
            }
            Some(None) => self.open = None,
            None => {}
        }
        cx.notify();
    }

    /// The user reads the correction, so its notification has nothing more to say.
    fn seen(&self, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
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

    fn ids(&self) -> Vec<FaultId> {
        let id = |entry: &Entry| if let Entry::Fault { id, .. } = entry { Some(id.clone()) } else { None };
        self.entries.iter().filter_map(id).collect()
    }

    /// The error after or before this one, in the order of the list.
    fn beside(&self, id: &FaultId, by: isize) -> Option<FaultId> {
        let ids = self.ids();
        let at = ids.iter().position(|known| known == id)?;
        ids.get(at.checked_add_signed(by)?).cloned()
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let next = match &self.picked {
            Some(picked) => self.beside(picked, by).or_else(|| Some(picked.clone())),
            None => None,
        };
        self.picked = next.filter(|id| self.ids().contains(id)).or_else(|| self.ids().into_iter().next());
        let is_it = |entry: &Entry| matches!(entry, Entry::Fault { id, .. } if Some(id) == self.picked.as_ref());
        if let Some(at) = self.entries.iter().position(is_it) {
            // The head of the first group comes back with its first line.
            self.list.scroll_to_reveal_item(if at == 1 { 0 } else { at });
        }
        cx.notify();
    }

    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // With Enter, a button that has the focus does its own work.
        let is_here = self.focus.is_focused(window);
        let key = event.keystroke.key.as_str();
        let alt = event.keystroke.modifiers.alt;
        if let Some(open) = &self.open {
            match key {
                "up" | "down" if alt => {
                    let next = self.beside(&open.id, if key == "up" { -1 } else { 1 });
                    if next.is_some() {
                        self.select(next, cx);
                    }
                }
                "down" => open.scroll_by(60.),
                "up" => open.scroll_by(-60.),
                "pagedown" => open.scroll_by(400.),
                "pageup" => open.scroll_by(-400.),
                _ => return,
            }
        } else {
            match key {
                "down" | "up" => {
                    self.step(if key == "up" { -1 } else { 1 }, cx);
                    self.focus.focus(window, cx);
                }
                "enter" if is_here && self.picked.is_some() => self.select(self.picked.clone(), cx),
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_none() {
            return cx.propagate();
        }
        self.select(None, cx);
        self.focus.focus(window, cx);
    }

    fn study(&self, fault: &FaultId, cx: &mut Context<Self>) {
        cx.command(Command::StudyFault { fault: fault.clone() });
    }

    fn ignore(&self, fault: &FaultId, ignored: bool, cx: &mut Context<Self>) {
        cx.command(Command::IgnoreFault { fault: fault.clone(), ignored });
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
        let mut settings = cx.replica().settings.clone();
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
        let fault = self.open.as_ref().and_then(|open| cx.replica().faults.get(&open.id).cloned());
        div()
            .id("faults-page")
            .role(accesskit::Role::Main)
            .aria_label("Erreurs de l’app")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::pressed))
            .on_action(cx.listener(Self::close))
            .size_full()
            .child(match fault {
                Some(fault) => self.detail(&fault, window, cx).into_any_element(),
                None => self.page(window, cx).into_any_element(),
            })
    }
}
