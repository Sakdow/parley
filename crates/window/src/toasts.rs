//! What happens outside the thread on the screen, at the bottom right.

use crate::{
    client::{Ask as _, News},
    go::{self, Overlay, Target},
    reviews::arrived::{self, Arrived},
    setup,
    shell::NOTICE,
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
        let detail = format!("Il manque {}.", setup::names(&missing));
        let later = cx.listener(|this, _: &ClickEvent, _, cx| this.setup_seen(cx));
        Some(
            Toast::new("toast-setup", Tone::Signal, "La mise en route n’est pas finie", detail)
                .child(Button::new("setup-later", "Plus tard").small().quiet().on_click(later))
                .child(Button::new("setup-open", "Voir").small().on_click(go::go(Target::Setup))),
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
            DecisionKind::Permission { .. } | DecisionKind::Question { .. } => {
                cx.replica().settings.notify.decisions && decision.thread != self.thread
            }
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
        let then = |target: Target| {
            let close = close();
            let go = go::go(target);
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                close(event, window, cx);
                go(event, window, cx);
            }
        };
        let button = |id: &'static str, label: &'static str| Button::new(id, label).small();
        let replica = cx.replica();
        Some(match &decision.kind {
            DecisionKind::FaultStudied { fault } => {
                let fault = replica.faults.get(fault)?;
                let cause =
                    fault.cure.as_ref().map_or("Claude n’a pas trouvé la cause.".into(), |cure| cure.cause.clone());
                Toast::new(key, Tone::Signal, "Correction proposée pour l’app", cause)
                    .child(button("later", "Plus tard").quiet().on_click(close()))
                    .child(button("read", "Voir").on_click(then(Target::Faults(Some(fault.id.clone())))))
            }
            DecisionKind::Permission { target, .. } => {
                self.question(key, decision, "Claude demande une permission", target.clone(), cx)?
            }
            DecisionKind::Question { text, .. } => {
                self.question(key, decision, "Claude pose une question", text.clone(), cx)?
            }
            DecisionKind::Stale(line) => {
                let repo = replica.repos.get(&line.repo).map(|repo| repo.name.as_str()).unwrap_or_default();
                let finding = crate::thread::finding(&line.finding);
                let detail = format!("{repo} · {}, ligne {} : {finding}", line.path, line.line);
                Toast::new(key, Tone::Signal, "Une consigne pour Claude semble fausse", detail)
                    .child(button("ignore", "Ignorer").quiet().on_click(close()))
                    .child(button("fix", "Corriger").on_click(go::open(Overlay::Rule(id.clone()))))
            }
            DecisionKind::Rule(rule) => Toast::new(key, Tone::Signal, "Règle proposée", rule.folder.clone())
                .child(button("ignore", "Refuser").quiet().on_click(close()))
                .child(button("read", "Lire la règle").on_click(go::open(Overlay::Rule(id.clone())))),
            DecisionKind::PullArrived { .. } | DecisionKind::MessagesReady { .. } | DecisionKind::Conflict { .. } => {
                return None;
            }
        })
    }

    /// A question of another thread. « Plus tard » only hides it, because Claude waits for an answer.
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
                .child(Button::new("later", "Plus tard").small().quiet().on_click(later))
                .child(Button::new("answer", "Répondre").small().on_click(go::go(Target::Thread(thread)))),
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
        let setup = self.setup(cx).map(IntoElement::into_any_element);
        let cards = decisions.iter().filter_map(|decision| self.card(decision, cx));
        let toasts: Vec<_> = setup.into_iter().chain(cards).take(MAX).collect();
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
