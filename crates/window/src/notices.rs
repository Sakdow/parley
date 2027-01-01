//! What happened outside the page, at the bottom of the sidebar. One card at a time: the others wait behind it.

use crate::{
    client::{Ask as _, News},
    go::{self, Overlay, Section, Target},
    reviews::arrived::{self, Arrived},
    setup,
    update::{self, Restart},
    words,
};
use protocol::{Answer, Command, Decision, DecisionId, DecisionKind, ThreadId, replica::Touch};
use std::collections::{HashMap, HashSet};
use ui::prelude::*;

pub struct Notices {
    thread: Option<ThreadId>,
    /// The page of the questions is open, and it shows the ones that wait.
    asks: bool,
    /// The user closed them in this window. The question stays open in its thread.
    later: HashSet<DecisionId>,
    arrived: HashMap<DecisionId, Entity<Arrived>>,
    /// This window asks for what the app misses.
    setup: bool,
    _news: Subscription,
}

/// A card before it is drawn, because it says how many wait behind it.
enum Card {
    Undone(String),
    Setup(String),
    Update(String),
    Arrived(Entity<Arrived>),
    Decision(Box<Decision>),
}

impl Notices {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let mut this = Self {
                thread: None,
                asks: false,
                later: HashSet::new(),
                arrived: HashMap::new(),
                setup: false,
                _news: cx.subscribe_in(&client, window, |this: &mut Self, _, news, _, cx| {
                    if let News::Loaded | News::Touch(Touch::Shell) = news {
                        this.welcome(cx);
                        this.setup |= setup::ask_now(cx);
                        cx.notify();
                    }
                }),
            };
            let update = update::entity(cx);
            cx.observe(&update, |_, _, cx| cx.notify()).detach();
            this.welcome(cx);
            this.setup = setup::ask_now(cx);
            this
        })
    }

    /// What the page shows already gets no card.
    pub fn set_page(&mut self, thread: Option<ThreadId>, asks: bool, cx: &mut Context<Self>) {
        (self.thread, self.asks) = (thread, asks);
        cx.notify();
    }

    /// The setup page is open: the card that leads to it goes.
    pub fn setup_seen(&mut self, cx: &mut Context<Self>) {
        self.setup = false;
        cx.notify();
    }

    /// One card for each new pull request. It stays while it says that its review started.
    fn welcome(&mut self, cx: &mut Context<Self>) {
        let decisions = &cx.replica().decisions;
        let new: Vec<_> =
            decisions.values().filter(|one| one.is_open() && !self.arrived.contains_key(&one.id)).collect();
        let new = new.into_iter().filter_map(|one| {
            let DecisionKind::PullArrived { pull } = &one.kind else { return None };
            Some((one.id.clone(), one.workspace.clone(), pull.clone()))
        });
        for (id, workspace, pull) in new.collect::<Vec<_>>() {
            let arrived = Arrived::new(id.clone(), workspace, pull, cx);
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

    fn waits(&self, decision: &Decision, cx: &App) -> bool {
        if !decision.is_open() || self.later.contains(&decision.id) {
            return false;
        }
        match &decision.kind {
            DecisionKind::PullArrived { .. } | DecisionKind::MessagesReady { .. } => {
                decision.thread.is_none() || decision.thread != self.thread
            }
            DecisionKind::FaultStudied { .. } => true,
            DecisionKind::Conflict { .. } => false,
            DecisionKind::Question { .. } if self.asks => false,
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

    /// The cards, the first one on top. Claude stops for a question of a thread, so it comes before the others.
    fn cards(&self, cx: &mut Context<Self>) -> Vec<Card> {
        let update = update::entity(cx);
        let update = update.read(cx);
        let undone = update.undone.clone().map(Card::Undone);
        let missing = setup::to_ask(cx.replica());
        let setup = (self.setup && !missing.is_empty()).then(|| Card::Setup(words::sentence(&setup::names(&missing))));
        let ready = update.ready.clone().filter(|_| !update.later).map(Card::Update);
        // The answers of the user let Claude end its work, so they come before a restart that waits for it.
        let is_last = update.is_waiting() && !update.raised;
        let (ready, last) = if is_last { (None, ready) } else { (ready, None) };
        let decisions = cx.replica().decisions.values();
        let mut decisions: Vec<&Decision> =
            decisions.filter(|one| self.waits(one, cx) || self.is_started(one, cx)).collect();
        let rank = |one: &Decision| (!self.is_started(one, cx), !stops_claude(&one.kind));
        decisions.sort_by_key(|one| (rank(one), std::cmp::Reverse(one.created_at)));
        let decisions = decisions.into_iter().map(|one| match self.arrived.get(&one.id) {
            Some(arrived) => Card::Arrived(arrived.clone()),
            None => Card::Decision(Box::new(one.clone())),
        });
        undone.into_iter().chain(setup).chain(ready).chain(decisions).chain(last).collect()
    }

    fn draw(&self, card: Card, more: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let notice = match card {
            Card::Undone(version) => Self::undone(&version, cx),
            Card::Setup(missing) => Self::setup(missing, cx),
            Card::Update(version) => Self::update(&version, cx),
            Card::Arrived(arrived) => {
                arrived.update(cx, |arrived, _| arrived.set_more(more));
                return Some(arrived.into_any_element());
            }
            Card::Decision(decision) => self.decision(&decision, cx)?,
        };
        Some(notice.more(more).into_any_element())
    }

    fn setup(missing: String, cx: &mut Context<Self>) -> Notice {
        let later = cx.listener(|this, _: &ClickEvent, _, cx| this.setup_seen(cx));
        Notice::new("notice-setup", "Setup not finished", missing)
            .asks()
            .child(Button::new("setup-open", "View").small().on_click(go::go(Target::Setup)))
            .child(Button::new("setup-later", "Later").small().quiet().on_click(later))
    }

    /// The new version that did not start, until the user closes the message.
    fn undone(version: &str, cx: &mut Context<Self>) -> Notice {
        let update = update::entity(cx);
        let told = update.clone();
        let close = move |_: &ClickEvent, _: &mut Window, cx: &mut App| told.update(cx, |update, cx| update.told(cx));
        let about = go::go(Target::Settings(Section::About));
        let view = move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
            about(event, window, cx);
            // The action leaves from the button of this message, so the message goes after the page opens.
            let update = update.clone();
            cx.defer(move |cx| update.update(cx, |update, cx| update.told(cx)));
        };
        Notice::new("notice-undone", "Update undone", format!("Version {version} did not start"))
            .detail(format!("Back on {}", ::link::BUILD))
            .child(Button::new("undone-view", "View").small().on_click(view))
            .child(Button::new("undone-close", "Close").small().quiet().on_click(close))
    }

    /// The new version, until the user says later. The top bar keeps a mark that shows it again.
    fn update(version: &str, cx: &mut Context<Self>) -> Notice {
        let update = update::entity(cx);
        let restart = |now| {
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                window.dispatch_action(Box::new(Restart { now }), cx);
            }
        };
        let notice = Notice::new("notice-update", "Update", format!("Version {version} ready"));
        if update.read(cx).is_waiting() {
            let cancel =
                move |_: &ClickEvent, _: &mut Window, cx: &mut App| update.update(cx, |update, cx| update.cancel(cx));
            let now = Button::new("update-now", "Restart now").small().tip("Interrupts Claude");
            return notice
                .detail("Restarts when Claude is done")
                .child(now.on_click(restart(true)))
                .child(Button::new("update-cancel", "Cancel").small().quiet().on_click(cancel));
        }
        let later =
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| update.update(cx, |update, cx| update.later(cx));
        notice
            .detail("Opens at the next launch")
            .child(Button::new("update-restart", "Restart").small().on_click(restart(false)))
            .child(Button::new("update-later", "Later").small().quiet().on_click(later))
    }

    fn decision(&self, decision: &Decision, cx: &mut Context<Self>) -> Option<Notice> {
        let id = decision.id.clone();
        let key = SharedString::from(format!("notice-{id}"));
        let close = {
            let id = id.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.command(Command::Decide { decision: id.clone(), answer: Answer::Dismiss });
            }
        };
        let button = |id: &'static str, label: &'static str| Button::new(id, label).small();
        let replica = cx.replica();
        Some(match &decision.kind {
            DecisionKind::MessagesReady { pull, count } => arrived::ready(decision, pull, *count, cx)?,
            DecisionKind::FaultStudied { fault } => {
                let fault = replica.faults.get(fault)?;
                let cause = fault.cure.as_ref().map_or("Claude found no cause.".into(), |cure| cure.cause.clone());
                // The page of the error closes the card when it shows the error, so View only goes there.
                Notice::new(key, "App fix proposed", cause)
                    .asks()
                    .child(button("read", "View").on_click(go::go(Target::Faults(Some(fault.id.clone())))))
                    .child(button("later", "Later").quiet().on_click(close))
            }
            DecisionKind::Permission { target, .. } => {
                self.question(key, decision, "Permission", target.clone(), cx)?
            }
            DecisionKind::Question { text, .. } => self.question(key, decision, "Question", text.clone(), cx)?,
            DecisionKind::Withdraw { title, .. } => {
                self.question(key, decision, "Comment to remove", title.clone(), cx)?
            }
            DecisionKind::Rewrite { title, .. } => {
                self.question(key, decision, "Comment to change", title.clone(), cx)?
            }
            DecisionKind::Stale(line) => {
                let repo = replica.repos.get(&line.repo).map(|repo| repo.name.as_str()).unwrap_or_default();
                Notice::new(key, "Instruction looks wrong", crate::thread::finding(&line.finding))
                    .asks()
                    .detail(format!("{repo}, {} line {}", line.path, line.line))
                    .child(button("fix", "Fix").on_click(go::open(Overlay::Rule(id))))
                    .child(button("ignore", "Ignore").quiet().on_click(close))
            }
            DecisionKind::Rule(rule) => Notice::new(key, "Proposed rule", rule.folder.clone())
                .asks()
                .child(button("read", "Read rule").on_click(go::open(Overlay::Rule(id))))
                .child(button("ignore", "Decline").quiet().on_click(close)),
            DecisionKind::PullArrived { .. } | DecisionKind::Conflict { .. } => return None,
        })
    }

    /// A question of another thread. "Later" only hides it, because Claude waits for an answer.
    fn question(
        &self,
        key: SharedString,
        decision: &Decision,
        kind: &'static str,
        text: String,
        cx: &mut Context<Self>,
    ) -> Option<Notice> {
        let thread = decision.thread.clone()?;
        let name = cx.replica().threads.get(&thread)?.title.clone();
        let id = decision.id.clone();
        let later = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.later.insert(id.clone());
            cx.notify();
        });
        Some(
            Notice::new(key, kind, text)
                .asks()
                .detail(name)
                .child(Button::new("answer", "Answer").small().on_click(go::go(Target::Thread(thread))))
                .child(Button::new("later", "Later").small().quiet().on_click(later)),
        )
    }
}

fn stops_claude(kind: &DecisionKind) -> bool {
    matches!(
        kind,
        DecisionKind::Permission { .. }
            | DecisionKind::Question { .. }
            | DecisionKind::Withdraw { .. }
            | DecisionKind::Rewrite { .. }
    )
}

impl Render for Notices {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut cards = self.cards(cx).into_iter();
        let first = cards.next();
        let more = cards.count();
        side_notice(first.and_then(|card| self.draw(card, more, cx)))
    }
}
