//! The steps that send the work of a thread. The user reads the plan, changes it, then clicks.

mod choice;
mod facts;
mod plan;
mod sent;
mod unsent;

use crate::{
    client::{Ask as _, about},
    go::{self, Go, Target},
    words,
};
use choice::Choice;
use gpui_kit::component::input::InputEvent;
use protocol::{
    Command, Delivery, DeliveryPlan, DeliveryRisk, Outgoing, PullId, Query, Reply, SendWhen, ThreadId, ThreadStatus,
    TurnId,
};
use std::time::Duration;
use ui::prelude::*;

const SLOW: Duration = Duration::from_millis(300);

pub struct Deliver {
    thread: ThreadId,
    focus: FocusHandle,
    scroll: ScrollHandle,
    stage: Stage,
    slow: bool,
    sending: bool,
    question: Option<Task<()>>,
    _watch: Subscription,
}

enum Stage {
    Waiting,
    Refused(SharedString),
    Plan(Box<Choice>),
    /// No file changed and no commit waits.
    Nothing,
    /// The last delivery of the thread, while it runs and after.
    Sent,
}

/// One switch of the plan.
#[derive(Clone, Copy)]
enum Step {
    Commit(usize),
    Pull(usize),
    Push(usize),
    Parent(usize),
    Follow,
}

impl EventEmitter<DismissEvent> for Deliver {}

impl Deliver {
    pub fn new(thread: ThreadId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let watch = cx.subscribe(&client, |this: &mut Self, _, news, cx| {
                if about(news, &this.thread) {
                    cx.notify();
                }
            });
            cx.on_release(|this: &mut Self, cx| {
                if let Stage::Plan(choice) = &this.stage {
                    unsent::keep(&this.thread, choice, cx);
                }
            })
            .detach();
            let mut this = Self {
                thread,
                focus: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                stage: Stage::Sent,
                slow: false,
                sending: false,
                question: None,
                _watch: watch,
            };
            if !this.is_news(cx) {
                this.prepare(window, cx);
            }
            this
        })
    }

    fn last<'a>(&self, cx: &'a App) -> Option<&'a Delivery> {
        cx.replica().open.get(&self.thread)?.deliveries.values().max_by_key(|delivery| delivery.at)
    }

    /// True if the last delivery is still the last thing of the thread.
    fn is_news(&self, cx: &App) -> bool {
        let Some(last) = self.last(cx) else { return false };
        let turn = cx.replica().open.get(&self.thread).and_then(|open| open.last_turn());
        last.is_sending() || turn.is_none_or(|turn| turn.started_at <= last.at)
    }

    fn is_working(&self, cx: &App) -> bool {
        cx.replica().threads.get(&self.thread).is_some_and(|thread| thread.status == ThreadStatus::Working)
    }

    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.stage, self.slow) = (Stage::Waiting, false);
        self.focus.focus(window, cx);
        let answer = cx.ask(Query::Plan { thread: self.thread.clone() });
        self.question = Some(cx.spawn_in(window, async move |this, cx| {
            let late = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    cx.background_executor().timer(SLOW).await;
                    let _ = this.update(cx, |this, cx| {
                        this.slow = true;
                        cx.notify();
                    });
                }
            });
            let answer = answer.await;
            drop(late);
            let _ = this.update_in(cx, |this, window, cx| {
                this.stage = match answer {
                    Ok(Reply::Plan(plan)) if plan.repos.is_empty() => Stage::Nothing,
                    Ok(Reply::Plan(plan)) => Stage::Plan(Box::new(Choice::new(plan, window, cx))),
                    Ok(_) => Stage::Nothing,
                    Err(refusal) => Stage::Refused(words::refusal(&refusal).0.into()),
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn flip(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Plan(choice) = &mut self.stage else { return };
        match step {
            Step::Follow => choice.follow ^= true,
            Step::Commit(at) => choice.repos[at].commit ^= true,
            Step::Pull(at) => {
                if let Ok(on) = &mut choice.repos[at].pull {
                    *on ^= true;
                }
            }
            Step::Push(at) => {
                if let Some(repo) = choice.repos.get_mut(at) {
                    repo.push ^= true;
                }
            }
            Step::Parent(at) => {
                if let Some((_, on)) = &mut choice.repos[at].parent {
                    *on ^= true;
                }
            }
        }
        self.give_back(window, cx);
    }

    fn unfold(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Stage::Plan(choice) = &mut self.stage {
            choice.repos[at].shows_files ^= true;
        }
        self.give_back(window, cx);
    }

    /// After a click, Enter is for the main button again.
    fn give_back(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !window.last_input_was_keyboard() {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn typed_message(&mut self, at: usize, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let (InputEvent::Change, Stage::Plan(choice)) = (event, &mut self.stage) {
            choice.repos[at].follow_message(window, cx);
        }
        self.typed(event, window, cx);
    }

    fn typed(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { .. } => self.enter(window, cx),
            _ => cx.notify(),
        }
    }

    /// A key that the user still holds from the page before must not send anything.
    fn pressed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let enter = event.keystroke.key == "enter" && !event.keystroke.modifiers.modified();
        if enter && !event.is_held && self.focus.is_focused(window) {
            cx.stop_propagation();
            self.enter(window, cx);
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Plan(choice) = &self.stage else { return };
        let plan = choice.read(cx);
        if !facts::risks(&plan.risks, &plan).iter().any(facts::is_secret) {
            self.send(window, cx);
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Stage::Plan(choice) = &self.stage else { return };
        let plan = choice.read(cx);
        if self.sending || facts::missing(&plan).is_some() || self.is_working(cx) {
            return;
        }
        self.sending = true;
        self.focus.focus(window, cx);
        let done = cx.command_result(Command::Deliver(plan));
        let thread = self.thread.clone();
        // The answer can come after the sheet closed. The texts of a plan that left do not come back.
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                this.sending = false;
                if done.is_ok() {
                    this.stage = Stage::Sent;
                }
                cx.notify();
            });
            if done.is_ok() {
                cx.update(|cx| unsent::forget(&thread, cx));
            }
        })
        .detach();
        cx.notify();
    }

    fn ask_claude(&mut self, text: String, cx: &mut Context<Self>) {
        cx.command(Command::Send(Outgoing {
            thread: self.thread.clone(),
            turn: TurnId::new(),
            text,
            attachments: Vec::new(),
            when: SendWhen::Now,
        }));
        cx.emit(DismissEvent);
    }

    fn fix_checks(&mut self, pull: PullId, cx: &mut Context<Self>) {
        cx.command(Command::FixChecks { thread: self.thread.clone(), turn: TurnId::new(), pull });
        cx.emit(DismissEvent);
    }

    /// The sheet closes first, so the action finds the keyboard where the user left it.
    fn leave(target: Target, window: &mut Window, cx: &mut Context<Self>) {
        window.dispatch_action(Box::new(go::Close), cx);
        window.dispatch_action(Box::new(Go(target)), cx);
    }

    fn solve(&mut self, risk: &DeliveryRisk, plan: &DeliveryPlan, window: &mut Window, cx: &mut Context<Self>) {
        match (facts::ask(risk, plan), risk) {
            (Some(text), _) => self.ask_claude(text, cx),
            (None, DeliveryRisk::Secret { repo, path, line, .. }) => {
                let target = Target::File { repo: repo.clone(), path: path.clone(), line: Some(*line) };
                Self::leave(target, window, cx);
            }
            _ => {}
        }
    }
}

impl Focusable for Deliver {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Deliver {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.stage {
            Stage::Plan(choice) => self.plan(choice, window, cx),
            Stage::Sent => self.sent(cx),
            Stage::Nothing => plan::note("Nothing to ship", "No file changed since the last ship.", cx),
            Stage::Waiting if self.slow => plan::note("Preparing plan…", "Reading files and branch.", cx),
            Stage::Waiting => return div().id("deliver-sheet").track_focus(&self.focus).into_any_element(),
            Stage::Refused(why) => {
                let again = cx.listener(|this, _: &ClickEvent, window, cx| this.prepare(window, cx));
                plan::note("Plan not ready", why.clone(), cx)
                    .child(div().row().justify_end().child(Button::new("again", "Retry").on_click(again)))
            }
        };
        content.track_focus(&self.focus).on_key_down(cx.listener(Self::pressed)).test_support().into_any_element()
    }
}
