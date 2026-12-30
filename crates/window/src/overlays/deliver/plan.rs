//! The plan: what leaves, the texts that the user corrects, what can go wrong, then the button.

use super::{
    Deliver, Step,
    choice::{Choice, RepoChoice},
    facts::{self, NoPull, RiskText},
};
use crate::{
    client::Ask as _,
    go::{Close, Section, Target},
    words,
};
use protocol::{DeliveryPlan, DeliveryRisk, RepoDelivery};
use ui::prelude::*;

const WIDTH: f32 = 540.;
/// The part of the window that the sheet can take, because it starts below the top.
const SHARE: f32 = 0.84;
/// The most that the list of the files takes.
const FILES: f32 = 130.;
const LINE: f32 = 34.;
/// A text of one line that the user can change.
const FIELD: f32 = 36.;

/// The frame of the sheet in all its states.
pub fn sheet(title: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let title = div().fill().truncate().type_title().text_color(cx.colors().text_strong).child(title.into());
    let close = Button::icon("close", Icon::Close, "Close").key("Esc").on_click(|_, window, cx| {
        window.dispatch_action(Box::new(Close), cx);
    });
    let head = div().row().flex_none().pb(px(4.)).child(title).child(close);
    div()
        .id("deliver-sheet")
        .role(accesskit::Role::Dialog)
        .aria_label("Ship")
        .floating(cx)
        .col()
        .w(px(WIDTH))
        .pl(px(18.))
        .pr(px(14.))
        .pt(px(12.))
        .pb(px(14.))
        .child(head)
}

pub fn note(title: &'static str, detail: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    sheet("Ship", cx).child(
        div()
            .col()
            .pb(px(4.))
            .child(div().child(title))
            .child(div().text_color(cx.colors().text_faint).child(detail.into())),
    )
}

/// The foot of the sheet: what it says, then the buttons that the caller adds.
pub fn footer(text: impl IntoElement, cx: &App) -> Div {
    let c = cx.colors();
    let text = div().row().fill().gap(px(8.)).text_color(c.text_soft).child(text);
    div().row().flex_none().gap(px(8.)).mt(px(10.)).pt(px(12.)).border_t_1().border_color(c.line).child(text)
}

impl Deliver {
    pub(super) fn plan(&self, choice: &Choice, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let plan = choice.read(cx);
        let title = match choice.repos.as_slice() {
            [one] => format!("Ship to {}", one.name),
            many => format!("Ship to {}", words::count(many.len(), "repo")),
        };
        let several = choice.repos.len() > 1;
        let repos = choice.repos.iter().zip(&choice.plan.repos).enumerate().map(|(at, (repo, plan))| {
            div()
                .col()
                .when(several, |el| {
                    el.pt(px(if at == 0 { 0. } else { 14. })).child(div().strong().child(repo.name.clone()))
                })
                .child(Self::files(at, repo, plan, cx))
                .children(repo.commit.then(|| Self::message(at, repo, window, cx)))
                .when(repo.sends_pull(), |el| el.children(Self::texts(at, repo, window, cx)))
                .child(div().h(px(8.)))
                .when(plan.commit.is_some(), |el| {
                    el.child(Self::step(("commit", at), Step::Commit(at), repo.commit, "Commit", "", cx))
                })
                .child(Self::pull(at, repo, plan, cx))
                .children(repo.parent.as_ref().map(|(parent, on)| {
                    let detail = format!("It pins a commit of {}", repo.name);
                    Self::step(("parent", at), Step::Parent(at), *on, format!("Update {parent}"), detail, cx)
                }))
        });
        let sends_pull = choice.sends_pull();
        let leaves = choice.leaves();
        let follow = choice.follow && leaves;
        let detail = if leaves { "" } else { "Needs a PR" };
        let follow = Self::step("follow", Step::Follow, follow, "Follow the checks", detail, cx);
        let risks = facts::risks(&plan.risks, &plan);
        let secrets = risks.iter().filter(|risk| facts::is_secret(risk)).count();
        let is_untested = |risk: &DeliveryRisk| matches!(risk, DeliveryRisk::NotTested { .. });
        let shown = risks.iter().enumerate().filter(|(_, risk)| !is_untested(risk));
        let rows: Vec<_> = shown.map(|(at, risk)| Self::risk(at, risk, &plan, cx)).collect();
        let body = div()
            .col()
            .children(repos)
            .when(choice.plan.repos.iter().any(facts::leaves), |el| el.child(follow))
            .when(!rows.is_empty(), |el| el.child(div().h(px(6.)).flex_none()).children(rows));
        let working = self.is_working(cx);
        let missing = facts::missing(&plan);
        let untested = risks.iter().position(is_untested);
        let text = match (missing, untested) {
            _ if working => said("Claude still working in this thread"),
            (Some(missing), _) => said(missing),
            _ if secrets == 1 => said("Check this line before shipping"),
            _ if secrets > 1 => said("Check these lines before shipping"),
            (None, Some(at)) => Self::untested(at, &risks[at], &plan, cx),
            (None, None) => facts::tests(&plan, false, cx.now(), cx.zone()).unwrap_or_default().into_any_element(),
        };
        let name = match (secrets, sends_pull, untested) {
            (1.., ..) => "Ship anyway",
            (_, true, Some(_)) => "Open PR without tests",
            (_, true, None) => "Open PR",
            _ => match (plan.repos.iter().any(|repo| repo.commit.is_some()), leaves) {
                (true, true) => "Commit and push",
                (true, false) => "Commit",
                (false, true) => "Push",
                (false, false) => "Ship",
            },
        };
        let send = Button::new("deliver-now", name)
            .disabled(working || missing.is_some())
            .busy(self.sending)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.send(window, cx)));
        let send = if secrets > 0 { send } else { send.primary().key("Enter") };
        sheet(title, cx)
            .max_h(window.viewport_size().height * SHARE)
            .child(sheet_body("deliver-steps", &self.scroll, body, cx))
            .child(footer(text, cx).child(send))
    }

    /// The count of the files opens their list.
    fn files(at: usize, repo: &RepoChoice, plan: &RepoDelivery, cx: &Context<Self>) -> Div {
        let c = *cx.colors();
        let files = Button::new(("files", at), words::count(plan.files.len().saturating_sub(plan.moved), "file"))
            .quiet()
            .small()
            .after(if repo.shows_files { Icon::ChevronDown } else { Icon::ChevronRight })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.unfold(at, window, cx)));
        let list = || {
            let files = repo.files.clone();
            let high = (files.len() as f32 * size::CODE_LINE).min(FILES);
            let lines = uniform_list(("file-list", at), files.len(), move |range, _, _| {
                range.map(|line| div().truncate().child(files[line].clone())).collect::<Vec<_>>()
            });
            Self::frame(false, cx).py(px(5.)).type_code().text_color(c.text_soft).child(lines.w_full().h(px(high)))
        };
        let branch = div().fill().truncate().text_color(c.text_soft).child(format!("on {}", plan.branch));
        div()
            .col()
            .child(div().row().gap(px(2.)).ml(px(-8.)).child(files).child(branch))
            .when(repo.shows_files, |el| el.child(list()))
    }

    /// The pointer can click the whole line. The keyboard stops on the switch only.
    fn step(
        id: impl Into<ElementId>,
        step: Step,
        on: bool,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let c = *cx.colors();
        let (id, title, detail) = (id.into(), title.into(), detail.into());
        let this = cx.weak_entity();
        let switch = Switch::new(id.clone(), title.clone(), on).on_toggle(move |_, window, cx| {
            let _ = this.update(cx, |this, cx| this.flip(step, window, cx));
        });
        div()
            .id(SharedString::from(format!("{id}-line")))
            .row()
            .flex_none()
            .gap(px(10.))
            .w_full()
            .h(px(LINE))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.flip(step, window, cx)))
            .child(div().flex_none().child(title))
            .child(div().fill().truncate().text_color(c.text_faint).child(detail))
            .child(switch)
    }

    /// The frame around a text that the user can change.
    fn frame(focused: bool, cx: &App) -> Div {
        let c = *cx.colors();
        let edge = if focused { c.text_faint } else { c.line_strong };
        let frame = div().flex_none().mt(px(4.)).px(px(10.)).rounded(px(size::RADIUS_FIELD));
        frame.border_1().border_color(edge).bg(c.window)
    }

    fn label(name: &'static str, cx: &App) -> Div {
        div().flex_none().pt(px(12.)).type_body().text_color(cx.colors().text_soft).child(name)
    }

    fn message(at: usize, repo: &RepoChoice, window: &Window, cx: &Context<Self>) -> Div {
        let focused = repo.message.focus_handle(cx).is_focused(window);
        let field = Field::new(&repo.message, "Commit message").bare();
        div()
            .col()
            .child(Self::label("Commit message", cx))
            .child(Self::frame(focused, cx).id(("message", at)).test_support().row().h(px(FIELD)).child(field))
    }

    fn texts(at: usize, repo: &RepoChoice, window: &Window, cx: &Context<Self>) -> [Div; 2] {
        let on = |focus: FocusHandle| focus.is_focused(window);
        let title = Field::new(&repo.title, "PR title").bare();
        let title = Self::frame(on(repo.title.focus_handle(cx)), cx)
            .child(div().id(("title", at)).test_support().row().h(px(FIELD - 2.)).child(title));
        let body = Self::frame(on(repo.body.focus_handle(cx)), cx)
            .py(px(7.))
            .child(text_area(&repo.body, "PR description").id(("body", at)).test_support());
        [
            div().col().child(Self::label("PR title", cx)).child(title),
            div().col().child(Self::label("PR description", cx)).child(body),
        ]
    }

    fn pull(at: usize, repo: &RepoChoice, plan: &RepoDelivery, cx: &Context<Self>) -> AnyElement {
        let on = match &repo.pull {
            Ok(on) => *on,
            Err(why) if plan.push => {
                let title =
                    if let NoPull::Opened(number) = why { format!("Push to PR #{number}") } else { "Push".into() };
                return Self::step(("push", at), Step::Push(at), repo.push, title, "", cx).into_any_element();
            }
            Err(why) => return Self::no_pull(at, why, cx).into_any_element(),
        };
        let detail = if plan.commit.is_some() && !repo.commit {
            "Only the existing commits".to_string()
        } else {
            format!("to {}", plan.base)
        };
        Self::step(("pull", at), Step::Pull(at), on, "Push and open a PR", detail, cx).into_any_element()
    }

    /// No test ran on what leaves. Claude can run them first.
    fn untested(at: usize, risk: &DeliveryRisk, plan: &DeliveryPlan, cx: &Context<Self>) -> AnyElement {
        let RiskText { title, button, .. } = facts::risk(risk, plan);
        let title = facts::tests(plan, true, cx.now(), cx.zone()).unwrap_or(title);
        let solve = {
            let (risk, plan) = (risk.clone(), plan.clone());
            cx.listener(move |this, _: &ClickEvent, window, cx| this.solve(&risk, &plan, window, cx))
        };
        let text = div().id(("risk", at)).test_support().aria_label(title.clone()).child(title);
        let run = Button::new(("solve", at), button).small().quiet().tip("Claude runs them first").on_click(solve);
        div().row().gap(px(4.)).child(text).child(run).into_any_element()
    }

    fn no_pull(at: usize, why: &NoPull, cx: &Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let settings = cx.listener(|_, _: &ClickEvent, window, cx| {
            Self::leave(Target::Settings(Section::Reviews), window, cx);
        });
        div()
            .id(("no-pull", at))
            .test_support()
            .aria_label(why.text())
            .row()
            .flex_none()
            .gap(px(10.))
            .min_h(px(LINE))
            .child(div().flex_none().text_color(c.text_soft).child("Push and open a PR"))
            .child(div().fill().text_color(c.text_faint).child(why.text()))
            .when(*why != NoPull::NoToken, |el| el.child(icon(Icon::Lock).text_color(c.text_faint)))
            .when(*why == NoPull::NoToken, |el| {
                el.child(Button::new(("settings", at), "Settings").small().on_click(settings))
            })
    }

    fn risk(at: usize, risk: &DeliveryRisk, plan: &DeliveryPlan, cx: &Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let RiskText { title, detail, button } = facts::risk(risk, plan);
        let name = format!("{title}, {detail}");
        let solve = {
            let (risk, plan) = (risk.clone(), plan.clone());
            cx.listener(move |this, _: &ClickEvent, window, cx| this.solve(&risk, &plan, window, cx))
        };
        let act = Button::new(("solve", at), button).small().on_click(solve);
        let act = if facts::is_secret(risk) && at == 0 { act.primary() } else { act };
        div()
            .id(("risk", at))
            .test_support()
            .aria_label(name)
            .row()
            .flex_none()
            .gap(px(10.))
            .py(px(6.))
            .child(icon(Icon::Warning).text_color(c.removed))
            .child(
                div()
                    .col()
                    .fill()
                    .child(div().child(title))
                    .child(div().type_small().text_color(c.text_faint).truncate().child(detail)),
            )
            .child(act)
    }
}

fn said(text: &'static str) -> AnyElement {
    text.into_any_element()
}
