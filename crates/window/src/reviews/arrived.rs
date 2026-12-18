//! The notification of a new pull request. The user starts the review from it without leaving the thread.

use super::{is_hidden, say};
use crate::{
    client::Ask as _,
    go::{self, Overlay, Target},
    panel::pull::{lines, other_repos},
    words,
};
use gpui_kit::accesskit::Role;
use protocol::{
    Answer, Command, Decision, DecisionId, ObjectiveDraft, ObjectiveTemplate, PullId, Query, Reply, ReviewLaunch,
    Timestamp, WorkspaceId,
};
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
    templates: Vec<ObjectiveTemplate>,
    picked: usize,
    choosing: bool,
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
    let title = format!("PR #{}, {} à relire", pull.number, words::count(count as usize, "message"));
    let text = div().mt(px(6.)).text_color(cx.colors().text_soft).child(first.unwrap_or_else(|| pull.title.clone()));
    let card = notice(title, decision.created_at, cx).child(text).child(
        div()
            .row()
            .mt(px(12.))
            .gap(px(6.))
            .child(Button::new("ready-read", "Relire").on_click(read))
            .child(Button::new("ready-later", "Plus tard").quiet().on_click(move |_, _, cx| close(cx))),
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
        cx.new(|cx: &mut Context<Self>| {
            let slug = cx.replica().pulls.get(&pull).map(|pull| pull.slug.clone()).unwrap_or_default();
            let templates = cx.ask(Query::Templates { slug });
            cx.spawn(async move |this, cx| {
                let Ok(Reply::Templates(mut templates)) = templates.await else { return };
                let _ = this.update(cx, |this: &mut Self, cx| {
                    templates.retain(|template| !is_hidden(template, &cx.replica().settings.review));
                    this.templates = templates;
                    cx.notify();
                });
            })
            .detach();
            let (templates, picked) = (Vec::new(), 0);
            Self { decision, workspace, pull, at, templates, picked, choosing: false, started: false }
        })
    }

    /// The review runs and the notification says it.
    pub fn is_started(&self) -> bool {
        self.started
    }

    fn close(&self, cx: &mut App) {
        cx.command(Command::Decide { decision: self.decision.clone(), answer: Answer::Dismiss });
    }

    /// Without an objective to propose, the dialog asks for one. The engine closes the decision when the
    /// review starts.
    fn launch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(template) = self.templates.get(self.picked) else { return self.detail(window, cx) };
        let objective = ObjectiveDraft { title: template.title.clone(), detail: template.detail.clone() };
        let launch = ReviewLaunch {
            pull: self.pull.clone(),
            workspace: self.workspace.clone(),
            objectives: vec![objective],
            repos: other_repos(&self.pull, &self.workspace, cx).into_iter().map(|(repo, _)| repo).collect(),
            prompt: None,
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

    fn detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close(cx);
        window.dispatch_action(Box::new(go::Open(Overlay::Launch(self.pull.clone()))), cx);
    }

    /// The objective of the review. The user changes it here, or opens the dialog for more.
    fn objective(&self, cx: &mut Context<Self>) -> Option<Div> {
        let c = *cx.colors();
        let picked = self.templates.get(self.picked)?;
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.choosing = !this.choosing;
            cx.notify();
        });
        let button = div()
            .id("arrived-objective")
            .test_support()
            .role(Role::Button)
            .aria_label(format!("Changer l’objectif : {}", picked.title))
            .tab_index(0)
            .row()
            .gap(px(5.))
            .h(px(26.))
            .px(px(5.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line.opacity(0.))
            .text_color(c.text_soft)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.border_color(c.link))
            .on_click(toggle)
            .child(icon(Icon::Goal).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .child(div().min_w_0().truncate().child(format!("Objectif : {}", say::inside(&picked.title))))
            .child(icon(Icon::ChevronDown).size(px(13.)).text_color(c.text_faint));
        let menu = self.choosing.then(|| {
            let this = cx.weak_entity();
            let choose = move |picked: Option<usize>, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    (this.choosing, this.picked) = (false, picked.unwrap_or(this.picked));
                    cx.notify();
                });
            };
            let menu = Menu::new("objectives").width(WIDTH - 22.);
            let menu = self.templates.iter().enumerate().fold(menu, |menu, (index, template)| {
                let choose = choose.clone();
                menu.item(template.title.clone(), move |_, _, cx| choose(Some(index), cx)).checked(index == self.picked)
            });
            let more = cx.listener(|this, _: &ClickEvent, window, cx| {
                this.choosing = false;
                this.detail(window, cx);
            });
            let menu = menu.footer(Button::new("arrived-more", "Plusieurs objectifs").small().quiet().on_click(more));
            floating(Place::Above, menu, move |_, cx| choose(None, cx))
        });
        Some(div().relative().ml(px(-6.)).mt(px(13.)).flex().child(button.max_w_full()).children(menu))
    }
}

impl Render for Arrived {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let Some(pull) = cx.replica().pulls.get(&self.pull).cloned() else { return div().into_any_element() };
        let id = SharedString::from(format!("arrived-{}", self.decision));
        if self.started {
            let text = format!("Claude relit la PR #{}. Reste dans ton fil.", pull.number);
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
        let launch = cx.listener(|this, _: &ClickEvent, window, cx| this.launch(window, cx));
        let later = cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx));
        let open = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.close(cx);
            window.dispatch_action(Box::new(go::Go(Target::Review(this.pull.clone()))), cx);
        });
        let files = words::count(pull.files as usize, "fichier");
        let about = div()
            .row()
            .gap(px(8.))
            .type_small()
            .text_color(c.text_faint)
            .child(format!("{} #{}", words::file_name(&pull.slug), pull.number))
            .child(lines(pull.added, pull.removed, cx))
            .child(files);
        let card = notice("Nouvelle PR à relire", self.at, cx)
            .child(div().mt(px(6.)).truncate().child(pull.title.clone()))
            .child(about)
            .children(self.objective(cx))
            .child(
                div()
                    .row()
                    .mt(px(10.))
                    .gap(px(6.))
                    .child(Button::new("arrived-launch", "Lancer la review").on_click(launch))
                    .child(Button::new("arrived-open", "Ouvrir la PR").quiet().on_click(open))
                    .child(Button::new("arrived-later", "Plus tard").quiet().on_click(later)),
            );
        motion::rise(card, id, cx)
    }
}
