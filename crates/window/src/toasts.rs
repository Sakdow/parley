//! What happens outside the thread on the screen, at the bottom right.

use crate::{
    client::{Ask as _, News},
    go::{self, Overlay, Section, Target},
    reviews::arrived::{self, Arrived},
    setup,
    shell::NOTICE,
    update::{self, Restart},
    words,
};
use protocol::{
    Answer, Command, Decision, DecisionId, DecisionKind, Live, Refusal, RefusalCode, ThreadId, replica::Touch,
};
use std::collections::{HashMap, HashSet};
use ui::prelude::*;

/// More than three is noise. The others wait for their turn.
const MAX: usize = 3;

pub struct Toasts {
    thread: Option<ThreadId>,
    notices: Vec<(u64, Refusal)>,
    last: u64,
    /// The user closed them in this window. The question stays open in its thread.
    later: HashSet<DecisionId>,
    arrived: HashMap<DecisionId, Entity<Arrived>>,
    /// This window asks for what the app misses.
    setup: bool,
    _news: Subscription,
}

impl Toasts {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let mut this = Self {
                thread: None,
                notices: Vec::new(),
                last: 0,
                later: HashSet::new(),
                arrived: HashMap::new(),
                setup: false,
                _news: cx.subscribe_in(&client, window, |this: &mut Self, _, news, _, cx| this.hear(news, cx)),
            };
            let update = update::entity(cx);
            cx.observe(&update, |_, _, cx| cx.notify()).detach();
            this.welcome(cx);
            this.setup = setup::ask_now(cx);
            this
        })
    }

    pub fn set_thread(&mut self, thread: Option<ThreadId>, cx: &mut Context<Self>) {
        self.thread = thread;
        cx.notify();
    }

    /// The setup page is open: the toast that leads to it goes.
    pub fn setup_seen(&mut self, cx: &mut Context<Self>) {
        self.setup = false;
        cx.notify();
    }

    fn setup(&self, cx: &mut Context<Self>) -> Option<Toast> {
        let missing = setup::to_ask(cx.replica());
        if !self.setup || missing.is_empty() {
            return None;
        }
        let detail = format!("Missing: {}.", setup::names(&missing));
        let later = cx.listener(|this, _: &ClickEvent, _, cx| this.setup_seen(cx));
        Some(
            Toast::new("toast-setup", Tone::Signal, "Setup not finished", detail)
                .child(Button::new("setup-later", "Later").small().quiet().on_click(later))
                .child(Button::new("setup-open", "View").small().on_click(go::go(Target::Setup))),
        )
    }

    /// The new version that did not start, until the user closes the message.
    fn undone(cx: &mut Context<Self>) -> Option<Toast> {
        let update = update::entity(cx);
        let version = update.read(cx).undone.clone()?;
        let told = update.clone();
        let close = move |_: &ClickEvent, _: &mut Window, cx: &mut App| told.update(cx, |update, cx| update.told(cx));
        let about = go::go(Target::Settings(Section::About));
        let view = move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
            about(event, window, cx);
            // The action leaves from the button of this message, so the message goes after the page opens.
            let update = update.clone();
            cx.defer(move |cx| update.update(cx, |update, cx| update.told(cx)));
        };
        Some(
            Toast::new(
                "toast-undone",
                Tone::Plain,
                "Update undone",
                format!("Version {version} did not start. Back on {}.", ::link::BUILD),
            )
            .child(Button::new("undone-close", "Close").small().quiet().on_click(close))
            .child(Button::new("undone-view", "View").small().on_click(view)),
        )
    }

    /// The new version, until the user says later. The top bar keeps a mark that shows it again.
    fn update(cx: &mut Context<Self>) -> Option<Toast> {
        let update = update::entity(cx);
        let version = update.read(cx).ready.clone().filter(|_| !update.read(cx).later)?;
        let later =
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| update.update(cx, |update, cx| update.later(cx));
        let restart = |_: &ClickEvent, window: &mut Window, cx: &mut App| window.dispatch_action(Box::new(Restart), cx);
        Some(
            Toast::new(
                "toast-update",
                Tone::Plain,
                format!("Version {version} ready"),
                "Restart to open it now, or it opens next launch.",
            )
            .child(Button::new("update-later", "Later").small().quiet().on_click(later))
            .child(Button::new("update-restart", "Restart").small().on_click(restart)),
        )
    }

    fn hear(&mut self, news: &News, cx: &mut Context<Self>) {
        match news {
            // The editor shows both texts and asks which one to keep.
            News::Refused(refusal) if refusal.code == RefusalCode::Changed => {}
            News::Refused(refusal) => self.notice(refusal.clone(), cx),
            News::Live(live) => {
                if let Live::Trouble { refusal, .. } = &**live {
                    self.notice(refusal.clone(), cx);
                }
            }
            News::Loaded | News::Touch(Touch::Shell) => {
                self.welcome(cx);
                self.setup |= setup::ask_now(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    /// One notification for each new pull request. It stays while it says that its review started.
    fn welcome(&mut self, cx: &mut Context<Self>) {
        let decisions = &cx.replica().decisions;
        let new: Vec<_> =
            decisions.values().filter(|one| one.is_open() && !self.arrived.contains_key(&one.id)).collect();
        let new = new.into_iter().filter_map(|one| {
            let DecisionKind::PullArrived { pull } = &one.kind else { return None };
            Some((one.id.clone(), one.workspace.clone(), pull.clone(), one.created_at))
        });
        for (id, workspace, pull, at) in new.collect::<Vec<_>>() {
            let arrived = Arrived::new(id.clone(), workspace, pull, at, cx);
            cx.subscribe(&arrived, |this, _, _: &arrived::Done, cx| {
                this.welcome(cx);
                cx.notify();
            })
            .detach();
            self.arrived.insert(id, arrived);
        }
        let is_open = |id: &DecisionId| cx.replica().decisions.get(id).is_some_and(Decision::is_open);
        self.arrived.retain(|id, arrived| is_open(id) || arrived.read(cx).is_started());
    }

    fn notice(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        self.notices.retain(|(_, old)| *old != refusal);
        self.last += 1;
        let id = self.last;
        self.notices.push((id, refusal));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.notices.retain(|(other, _)| *other != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn waits(&self, decision: &Decision, cx: &App) -> bool {
        if !decision.is_open() || self.later.contains(&decision.id) {
            return false;
        }
        match &decision.kind {
            DecisionKind::PullArrived { .. } | DecisionKind::MessagesReady { .. } => {
                decision.thread.is_none() || decision.thread != self.thread
            }
            DecisionKind::FaultStudied { .. } => true,
            DecisionKind::Permission { .. }
            | DecisionKind::Question { .. }
            | DecisionKind::Withdraw { .. }
            | DecisionKind::Rewrite { .. } => cx.replica().settings.notify.decisions && decision.thread != self.thread,
            _ => decision.thread.is_none(),
        }
    }

    fn is_started(&self, decision: &Decision, cx: &App) -> bool {
        self.arrived.get(&decision.id).is_some_and(|arrived| arrived.read(cx).is_started())
    }

    fn card(&self, decision: &Decision, cx: &mut Context<Self>) -> Option<AnyElement> {
        match &decision.kind {
            DecisionKind::PullArrived { .. } => Some(self.arrived.get(&decision.id)?.clone().into_any_element()),
            DecisionKind::MessagesReady { pull, count } => arrived::ready(decision, pull, *count, cx),
            _ => self.decision(decision, cx).map(IntoElement::into_any_element),
        }
    }

    fn decision(&self, decision: &Decision, cx: &mut Context<Self>) -> Option<Toast> {
        let id = decision.id.clone();
        let key = SharedString::from(format!("toast-{id}"));
        let close = || {
            let id = id.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.command(Command::Decide { decision: id.clone(), answer: Answer::Dismiss });
            }
        };
        let button = |id: &'static str, label: &'static str| Button::new(id, label).small();
        let replica = cx.replica();
        Some(match &decision.kind {
            DecisionKind::FaultStudied { fault } => {
                let fault = replica.faults.get(fault)?;
                let cause = fault.cure.as_ref().map_or("Claude found no cause.".into(), |cure| cure.cause.clone());
                // The page of the error closes the notification when it shows the error, so View only goes there.
                Toast::new(key, Tone::Signal, "App fix proposed", cause)
                    .child(button("later", "Later").quiet().on_click(close()))
                    .child(button("read", "View").on_click(go::go(Target::Faults(Some(fault.id.clone())))))
            }
            DecisionKind::Permission { target, .. } => {
                self.question(key, decision, "Claude asks for permission", target.clone(), cx)?
            }
            DecisionKind::Question { text, .. } => {
                self.question(key, decision, "Question from Claude", text.clone(), cx)?
            }
            DecisionKind::Withdraw { title, .. } => {
                self.question(key, decision, "Claude wants to remove a point", title.clone(), cx)?
            }
            DecisionKind::Rewrite { title, .. } => {
                self.question(key, decision, "Claude wants to change a point", title.clone(), cx)?
            }
            DecisionKind::Stale(line) => {
                let repo = replica.repos.get(&line.repo).map(|repo| repo.name.as_str()).unwrap_or_default();
                let finding = crate::thread::finding(&line.finding);
                let detail = format!("{repo} · {}, line {}: {finding}", line.path, line.line);
                Toast::new(key, Tone::Signal, "Instruction looks wrong", detail)
                    .child(button("ignore", "Ignore").quiet().on_click(close()))
                    .child(button("fix", "Fix").on_click(go::open(Overlay::Rule(id.clone()))))
            }
            DecisionKind::Rule(rule) => Toast::new(key, Tone::Signal, "Proposed rule", rule.folder.clone())
                .child(button("ignore", "Decline").quiet().on_click(close()))
                .child(button("read", "Read rule").on_click(go::open(Overlay::Rule(id.clone())))),
            DecisionKind::PullArrived { .. } | DecisionKind::MessagesReady { .. } | DecisionKind::Conflict { .. } => {
                return None;
            }
        })
    }

    /// A question of another thread. "Later" only hides it, because Claude waits for an answer.
    fn question(
        &self,
        key: SharedString,
        decision: &Decision,
        title: &'static str,
        detail: String,
        cx: &mut Context<Self>,
    ) -> Option<Toast> {
        let thread = decision.thread.clone()?;
        let name = cx.replica().threads.get(&thread)?.title.clone();
        let id = decision.id.clone();
        let later = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.later.insert(id.clone());
            cx.notify();
        });
        Some(
            Toast::new(key, Tone::Signal, title, detail)
                .child(div().fill().pl(px(17.)).type_small().truncate().text_color(cx.colors().text_faint).child(name))
                .child(Button::new("later", "Later").small().quiet().on_click(later))
                .child(Button::new("answer", "Reply").small().on_click(go::go(Target::Thread(thread)))),
        )
    }
}

impl Render for Toasts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut decisions: Vec<Decision> = cx
            .replica()
            .decisions
            .values()
            .filter(|one| self.waits(one, cx) || self.is_started(one, cx))
            .cloned()
            .collect();
        decisions.sort_by_key(|decision| std::cmp::Reverse(decision.created_at));
        let undone = Self::undone(cx).map(IntoElement::into_any_element);
        let setup = self.setup(cx).map(IntoElement::into_any_element);
        let update = Self::update(cx).map(IntoElement::into_any_element);
        let cards = decisions.iter().filter_map(|decision| self.card(decision, cx));
        let toasts: Vec<_> = undone.into_iter().chain(setup).chain(update).chain(cards).take(MAX).collect();
        let notices: Vec<_> = self
            .notices
            .iter()
            .map(|(id, refusal)| {
                let (title, detail) = words::refusal(refusal);
                Toast::new(("notice", *id as usize), Tone::Bad, title, detail)
            })
            .collect();
        div().absolute().right(px(16.)).bottom(px(16.)).col().gap(px(8.)).children(toasts).children(notices)
    }
}
