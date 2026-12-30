//! The notices of a pull request: a new one, whose review starts without leaving the page, and a review to read.

use super::act;
use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use protocol::{Answer, Command, Decision, DecisionId, DecisionKind, PullId, WorkspaceId};
use std::time::Duration;
use ui::prelude::*;

/// How long the notice says that the review started.
const STARTED: Duration = Duration::from_secs(4);

pub struct Arrived {
    decision: DecisionId,
    workspace: WorkspaceId,
    pull: PullId,
    started: bool,
    /// The notices behind this one.
    more: usize,
}

/// The notice has nothing more to say.
pub struct Done;

impl EventEmitter<Done> for Arrived {}

/// The review of Claude is ready to read.
pub fn ready(decision: &Decision, pull: &PullId, count: u32, cx: &App) -> Option<Notice> {
    let replica = cx.replica();
    let pull = replica.pulls.get(pull)?;
    let first = replica.messages_of(&pull.id).first().map(|message| message.title.clone());
    let others = (count as usize).saturating_sub(1);
    let place = format!("{} #{}", words::file_name(&pull.slug), pull.number);
    let detail = match others {
        0 => place,
        _ => format!("And {}, {place}", words::count(others, "other comment")),
    };
    let close = {
        let decision = decision.id.clone();
        move |cx: &mut App| cx.command(Command::Decide { decision: decision.clone(), answer: Answer::Dismiss })
    };
    let read = {
        let (close, pull) = (close.clone(), pull.id.clone());
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            close(cx);
            window.dispatch_action(Box::new(go::Go(Target::Review(pull.clone()))), cx);
        }
    };
    let key = SharedString::from(format!("ready-{}", decision.id));
    let kind = if count == 0 { "Review ready, nothing found" } else { "Review ready" };
    Some(
        Notice::new(key, kind, first.unwrap_or_else(|| pull.title.clone()))
            .asks()
            .detail(detail)
            .on_open(read.clone())
            .child(Button::new("ready-read", "Read").small().on_click(read))
            .child(Button::new("ready-later", "Later").small().quiet().on_click(move |_, _, cx| close(cx))),
    )
}

/// The user saw the page of the pull request, so its notices have nothing more to say.
pub fn seen(pull: &PullId, cx: &mut App) {
    let decisions = cx.replica().decisions.values().filter(|one| one.is_open());
    let notices = decisions.filter(|one| match &one.kind {
        DecisionKind::PullArrived { pull: about } | DecisionKind::MessagesReady { pull: about, .. } => about == pull,
        _ => false,
    });
    let notices: Vec<_> = notices.map(|one| one.id.clone()).collect();
    for decision in notices {
        cx.command(Command::Decide { decision, answer: Answer::Dismiss });
    }
}

impl Arrived {
    pub fn new(decision: DecisionId, workspace: WorkspaceId, pull: PullId, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self { decision, workspace, pull, started: false, more: 0 })
    }

    pub fn set_more(&mut self, more: usize) {
        self.more = more;
    }

    /// The review runs and the notice says it.
    pub fn is_started(&self) -> bool {
        self.started
    }

    fn close(&self, cx: &mut App) {
        cx.command(Command::Decide { decision: self.decision.clone(), answer: Answer::Dismiss });
    }

    /// One click starts a pass with the other repos of the workspace. The engine closes the decision when the review
    /// starts.
    fn launch(&mut self, cx: &mut Context<Self>) {
        self.started = true;
        let answer = act::launch_in(&self.pull, self.workspace.clone(), cx);
        cx.spawn(async move |this, cx| {
            if answer.await.is_ok() {
                cx.background_executor().timer(STARTED).await;
            }
            let _ = this.update(cx, |this, cx| {
                this.started = false;
                cx.emit(Done);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Render for Arrived {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(pull) = cx.replica().pulls.get(&self.pull).cloned() else { return div().into_any_element() };
        let id = SharedString::from(format!("arrived-{}", self.decision));
        if self.started {
            return Notice::new(id, format!("Claude reads PR #{}", pull.number), "You can stay here.")
                .mark(Waves::new())
                .more(self.more)
                .into_any_element();
        }
        let launch = cx.listener(|this, _: &ClickEvent, _, cx| this.launch(cx));
        let later = cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx));
        let open = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close(cx);
            window.dispatch_action(Box::new(go::Go(Target::Review(this.pull.clone()))), cx);
        });
        let place = format!("{} #{}", words::file_name(&pull.slug), pull.number);
        let detail = format!("{}, {place}, {}", act::name(&pull.author), words::count(pull.files as usize, "file"));
        Notice::new(id, "New PR to review", pull.title)
            .asks()
            .detail(detail)
            .more(self.more)
            .on_open(open)
            .child(Button::new("arrived-launch", "Start review").small().on_click(launch))
            .child(Button::new("arrived-later", "Later").small().quiet().on_click(later))
            .into_any_element()
    }
}
