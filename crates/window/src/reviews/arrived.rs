//! The notification of a new pull request. The user starts the review from it without leaving the thread.

use crate::{
    client::Ask as _,
    go::{self, Target},
    panel::pull::{lines, other_repos},
    words,
};
use protocol::{Answer, Command, Decision, DecisionId, PullId, ReviewLaunch, Timestamp, WorkspaceId};
use std::time::Duration;
use ui::prelude::*;

const WIDTH: f32 = 392.;
/// How long the notification says that the review started.
const STARTED: Duration = Duration::from_secs(4);

pub struct Arrived {
    decision: DecisionId,
    workspace: WorkspaceId,
    pull: PullId,
    at: Timestamp,
    started: bool,
}

/// The notification has nothing more to say.
pub struct Done;

impl EventEmitter<Done> for Arrived {}

/// A notification of a review: the title, its time, then what the caller adds.
fn notice(title: impl Into<SharedString>, at: Timestamp, cx: &App) -> Div {
    let c = *cx.colors();
    div()
        .floating(cx)
        .occlude()
        .type_body()
        .text_color(c.text)
        .col()
        .w(px(WIDTH))
        .pt(px(11.))
        .pb(px(8.))
        .pl(px(16.))
        .pr(px(16.))
        .child(
            div()
                .row()
                .gap(px(8.))
                .child(Dot::new(Tone::Signal))
                .child(div().fill().truncate().strong().child(title.into()))
                .child(div().flex_none().type_small().text_color(c.text_faint).child(words::ago(
                    cx.now(),
                    at,
                    cx.zone(),
                ))),
        )
}

/// The messages of a review wait for the user.
pub fn ready(decision: &Decision, pull: &PullId, count: u32, cx: &App) -> Option<AnyElement> {
    let replica = cx.replica();
    let pull = replica.pulls.get(pull)?;
    let first = replica.messages_of(&pull.id).first().map(|message| message.title.clone());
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
    let title = format!("PR #{}, {} to review", pull.number, words::count(count as usize, "message"));
    let text = div().mt(px(6.)).text_color(cx.colors().text_soft).child(first.unwrap_or_else(|| pull.title.clone()));
    let card = notice(title, decision.created_at, cx).child(text).child(
        div()
            .row()
            .mt(px(12.))
            .gap(px(6.))
            .child(Button::new("ready-read", "Review").on_click(read))
            .child(Button::new("ready-later", "Later").quiet().on_click(move |_, _, cx| close(cx))),
    );
    Some(motion::rise(card, SharedString::from(format!("ready-{}", decision.id)), cx))
}

impl Arrived {
    pub fn new(
        decision: DecisionId,
        workspace: WorkspaceId,
        pull: PullId,
        at: Timestamp,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|_| Self { decision, workspace, pull, at, started: false })
    }

    /// The review runs and the notification says it.
    pub fn is_started(&self) -> bool {
        self.started
    }

    fn close(&self, cx: &mut App) {
        cx.command(Command::Decide { decision: self.decision.clone(), answer: Answer::Dismiss });
    }

    /// One click starts a pass with the other repos of the workspace. The engine closes the decision when the review
    /// starts.
    fn launch(&mut self, cx: &mut Context<Self>) {
        let launch = ReviewLaunch {
            pull: self.pull.clone(),
            workspace: self.workspace.clone(),
            intent: String::new(),
            focus: String::new(),
            repos: other_repos(&self.pull, &self.workspace, cx).into_iter().map(|(repo, _)| repo).collect(),
            fresh: false,
        };
        self.started = true;
        let answer = cx.command_result(Command::LaunchReview(launch));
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
        let c = *cx.colors();
        let Some(pull) = cx.replica().pulls.get(&self.pull).cloned() else { return div().into_any_element() };
        let id = SharedString::from(format!("arrived-{}", self.decision));
        if self.started {
            let text = format!("Claude is reviewing PR #{}. Stay in your thread.", pull.number);
            let line = div().row().gap(px(10.)).child(Waves::new()).child(div().fill().child(text));
            let card = div()
                .floating(cx)
                .occlude()
                .type_body()
                .text_color(c.text)
                .w(px(WIDTH))
                .px(px(16.))
                .py(px(12.))
                .child(line);
            return card.into_any_element();
        }
        let launch = cx.listener(|this, _: &ClickEvent, _, cx| this.launch(cx));
        let later = cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx));
        let open = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close(cx);
            window.dispatch_action(Box::new(go::Go(Target::Review(this.pull.clone()))), cx);
        });
        let files = words::count(pull.files as usize, "file");
        let about = div()
            .row()
            .gap(px(8.))
            .type_small()
            .text_color(c.text_faint)
            .child(format!("{} #{}", words::file_name(&pull.slug), pull.number))
            .child(lines(pull.added, pull.removed, cx))
            .child(files);
        let card = notice("New PR to review", self.at, cx)
            .child(div().mt(px(6.)).truncate().child(pull.title.clone()))
            .child(about)
            .child(
                div()
                    .row()
                    .mt(px(10.))
                    .gap(px(6.))
                    .child(Button::new("arrived-launch", "Start review").on_click(launch))
                    .child(Button::new("arrived-open", "Open PR").quiet().on_click(open))
                    .child(Button::new("arrived-later", "Later").quiet().on_click(later)),
            );
        motion::rise(card, id, cx)
    }
}
