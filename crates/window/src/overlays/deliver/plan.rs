//! The plan: one switch by step, what can go wrong, then the button.

use super::{
    Deliver, Step,
    choice::{Choice, RepoChoice},
    facts::{self, NoPull, RiskText},
};
use crate::{
    go::{Section, Target},
    words,
};
use protocol::{DeliveryPlan, DeliveryRisk, RepoDelivery};
use ui::prelude::*;

pub const WIDTH: f32 = 420.;
/// Where the sheet starts in the window, and the space that it leaves under it.
const AROUND: f32 = size::TOP_BAR + size::TAB_BAR + 24.;
/// The most that the list of the files takes.
const FILES: f32 = 130.;

/// The frame of the sheet in all its states.
pub fn sheet(title: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let head = div().px(px(8.)).pt(px(6.)).pb(px(4.)).type_small().text_color(cx.colors().text_faint);
    div()
        .id("deliver-sheet")
        .role(accesskit::Role::Dialog)
        .aria_label("Livrer")
        .floating(cx)
        .col()
        .w(px(WIDTH))
        .p(px(6.))
        .child(head.child(title.into()))
}

pub fn note(title: &'static str, detail: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    sheet("Livrer", cx).child(
        div()
            .col()
            .px(px(8.))
            .pb(px(8.))
            .child(div().child(title))
            .child(div().type_small().text_color(cx.colors().text_faint).child(detail.into())),
    )
}

pub fn footer(text: impl Into<SharedString>, cx: &App) -> Div {
    let text = div().fill().type_small().text_color(cx.colors().text_faint).child(text.into());
    div().row().gap(px(8.)).pt(px(8.)).pb(px(4.)).pl(px(10.)).pr(px(4.)).child(text)
}

impl Deliver {
    pub(super) fn plan(&self, choice: &Choice, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let plan = choice.read(cx);
        let title = match choice.repos.as_slice() {
            [one] => format!("Livrer {}", one.name),
            many => format!("Livrer {}", words::count(many.len(), "repo")),
        };
        let several = choice.repos.len() > 1;
        let repos = choice.repos.iter().zip(&choice.plan.repos).enumerate().map(|(at, (repo, plan))| {
            div()
                .col()
                .when(several, |el| el.child(Self::repo_title(at, repo, plan, cx)))
                .children(plan.commit.is_some().then(|| Self::commit(at, repo, plan, window, cx)))
                .child(Self::pull(at, repo, plan, window, cx))
                .children(repo.parent.as_ref().map(|(parent, on)| {
                    let detail = format!("Il pointe vers un commit précis de {}", repo.name);
                    let title = format!("Mise à jour du repo {parent}");
                    Self::step(("parent", at), Step::Parent(at), *on, title, detail, cx)
                }))
        });
        let sends_pull = choice.sends_pull();
        let follow = choice.follow && sends_pull;
        let detail =
            if sends_pull { "Le résultat des checks arrive dans ce fil" } else { "Il faut une PR pour suivre la CI" };
        let follow = Self::step("follow", Step::Follow, follow, "Suivi de la CI", detail, cx);
        let risks = facts::risks(&plan.risks, &plan);
        let secrets = risks.iter().filter(|risk| facts::is_secret(risk)).count();
        let rows = risks.iter().enumerate().map(|(at, risk)| Self::risk(at, risk, &plan, cx));
        let body = div()
            .id("deliver-steps")
            .col()
            .min_h_0()
            .overflow_y_scroll()
            .children(repos)
            .when(choice.plan.repos.iter().any(|repo| repo.pull.is_some()), |el| el.child(follow))
            .when(!risks.is_empty(), |el| {
                el.child(div().h(px(1.)).flex_none().mx(px(10.)).my(px(6.)).bg(cx.colors().line)).children(rows)
            });
        let working = self.is_working(cx);
        let missing = facts::missing(&plan);
        let text = match missing {
            _ if working => "Claude travaille encore dans ce fil",
            Some(missing) => missing,
            None if secrets == 1 => "Relis cette ligne avant l’envoi",
            None if secrets > 1 => "Relis ces lignes avant l’envoi",
            None => "Rien ne part avant ton clic",
        };
        let send = Button::new("deliver-now", if secrets > 0 { "Livrer quand même" } else { "Livrer" })
            .disabled(working || missing.is_some())
            .busy(self.sending)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.send(window, cx)));
        let send = if secrets > 0 { send } else { send.primary().key("Entrée") };
        sheet(title, cx)
            .max_h(window.viewport_size().height - px(AROUND))
            .child(body)
            .child(footer(text, cx).child(send))
    }

    fn repo_title(at: usize, repo: &RepoChoice, plan: &RepoDelivery, cx: &App) -> Div {
        let c = *cx.colors();
        div()
            .row()
            .gap(px(8.))
            .px(px(10.))
            .pt(px(if at == 0 { 4. } else { 12. }))
            .pb(px(2.))
            .child(div().strong().child(repo.name.clone()))
            .child(div().fill().truncate().type_small().text_color(c.text_faint).child(plan.branch.clone()))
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
        let text = div().col().fill().child(div().truncate().child(title));
        let text = if detail.is_empty() {
            text
        } else {
            text.child(div().type_small().text_color(c.text_faint).child(detail))
        };
        div()
            .id(SharedString::from(format!("{id}-line")))
            .flex()
            .items_start()
            .gap(px(11.))
            .w_full()
            .px(px(9.))
            .py(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.flip(step, window, cx)))
            .child(div().mt(px(1.)).flex_none().child(switch))
            .child(text)
    }

    /// The frame around a text that the user can change.
    fn frame(focused: bool, cx: &App) -> Div {
        let c = *cx.colors();
        let edge = if focused { c.text_faint } else { c.line_strong };
        div().mx(px(4.)).mb(px(6.)).px(px(9.)).rounded(px(8.)).border_1().border_color(edge).bg(c.pane)
    }

    fn commit(at: usize, repo: &RepoChoice, plan: &RepoDelivery, window: &Window, cx: &Context<Self>) -> Div {
        let c = *cx.colors();
        let files = Button::new(("files", at), words::count(plan.files.len(), "fichier"))
            .quiet()
            .small()
            .after(if repo.shows_files { Icon::ChevronDown } else { Icon::ChevronRight })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.unfold(at, |repo| &mut repo.shows_files, window, cx);
            }));
        let line = Self::step(("commit", at), Step::Commit(at), repo.commit, "Commit", "", cx);
        let focused = repo.message.focus_handle(cx).is_focused(window);
        let field = Self::frame(focused, cx).child(
            div()
                .id(("message", at))
                .test_support()
                .row()
                .h(px(32.))
                .child(Field::new(&repo.message, "Message du commit").bare().code()),
        );
        let list = || {
            let files = repo.files.clone();
            let high = (files.len() as f32 * size::CODE_LINE).min(FILES);
            let lines = uniform_list(("file-list", at), files.len(), move |range, _, _| {
                range.map(|line| div().truncate().child(files[line].clone())).collect::<Vec<_>>()
            });
            Self::frame(false, cx).py(px(5.)).type_code().text_color(c.text_soft).child(lines.w_full().h(px(high)))
        };
        div()
            .col()
            .child(div().relative().child(line).child(div().absolute().right(px(4.)).top(px(5.)).child(files)))
            .when(repo.commit, |el| el.child(field))
            .when(repo.shows_files, |el| el.child(list()))
    }

    fn pull(at: usize, repo: &RepoChoice, plan: &RepoDelivery, window: &Window, cx: &Context<Self>) -> AnyElement {
        let on = match &repo.pull {
            Ok(on) => *on,
            Err(why) => return Self::no_pull(at, why, cx).into_any_element(),
        };
        let detail = if plan.commit.is_some() && !repo.commit {
            "Sans commit, seuls les commits déjà faits partent"
        } else if repo.body.read(cx).value().trim().is_empty() {
            "Sans description"
        } else {
            "Description en français, à relire avant l’envoi"
        };
        let title = format!("Push et PR vers {}", plan.base);
        let line = Self::step(("pull", at), Step::Pull(at), on, title, detail, cx);
        let read = Button::new(("read", at), if repo.shows_pull { "Replier" } else { "Relire" })
            .quiet()
            .small()
            .after(if repo.shows_pull { Icon::ChevronDown } else { Icon::ChevronRight })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.unfold(at, |repo| &mut repo.shows_pull, window, cx);
            }));
        let focused = repo.title.focus_handle(cx).is_focused(window) || repo.body.focus_handle(cx).is_focused(window);
        let texts = || {
            Self::frame(focused, cx)
                .child(
                    div()
                        .id(("title", at))
                        .test_support()
                        .row()
                        .h(px(32.))
                        .child(Field::new(&repo.title, "Titre de la PR").bare()),
                )
                .child(div().h(px(1.)).bg(cx.colors().line))
                .child(div().py(px(7.)).child(text_area(&repo.body, "Description de la PR")))
        };
        div()
            .col()
            .child(
                div()
                    .relative()
                    .child(line)
                    .when(on, |el| el.child(div().absolute().right(px(4.)).top(px(5.)).child(read))),
            )
            .when(on && repo.shows_pull, |el| el.child(texts()))
            .into_any_element()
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
            .gap(px(12.))
            .pl(px(10.))
            .pr(px(4.))
            .py(px(8.))
            .child(
                div().w(px(26.)).flex_none().flex().justify_center().child(icon(Icon::Lock).text_color(c.text_faint)),
            )
            .child(
                div()
                    .col()
                    .fill()
                    .child(div().text_color(c.text_soft).child("Push et PR"))
                    .child(div().type_small().text_color(c.text_faint).child(why.text())),
            )
            .when(*why == NoPull::NoToken, |el| {
                el.child(Button::new(("settings", at), "Réglages").small().on_click(settings))
            })
    }

    fn risk(at: usize, risk: &DeliveryRisk, plan: &DeliveryPlan, cx: &Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let RiskText { title, detail, button } = facts::risk(risk, plan);
        let color = if matches!(risk, DeliveryRisk::NotTested { .. }) { c.signal } else { c.removed };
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
            .gap(px(12.))
            .pl(px(10.))
            .pr(px(4.))
            .py(px(7.))
            .child(div().w(px(26.)).flex_none().flex().justify_center().child(icon(Icon::Warning).text_color(color)))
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
