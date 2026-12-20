use super::{Launch, say};
use crate::{client::Ask as _, words};
use gpui_kit::accesskit::Role;
use protocol::ReviewSettings;
use ui::prelude::*;

const WIDTH: f32 = 820.;
const HEAD: f32 = 45.;
const FOOT: f32 = 45.;
const SIDE: f32 = 300.;
/// The height of the dialog while the user reads the text for Claude.
const TEXT: f32 = 640.;
/// What the shell keeps under the dialog, and the top bar.
const OUTSIDE: f32 = 46. + size::TOP_BAR + 12.;

fn label(text: &'static str, end: impl IntoElement, cx: &App) -> Div {
    section_title(text, end, cx).flex_none().px(px(8.)).pt(px(15.)).pb(px(5.))
}

impl Launch {
    fn head(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let pull = cx.replica().pulls.get(&self.pull);
        let about = pull.map(|pull| format!("PR #{}, {}", pull.number, words::file_name(&pull.slug)));
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent));
        div()
            .row()
            .flex_none()
            .h(px(HEAD))
            .gap(px(8.))
            .pl(px(13.))
            .pr(px(12.))
            .border_b_1()
            .border_color(c.line)
            .child(icon(Icon::Goal))
            .child(div().flex_none().strong().child("Lancer une review"))
            .child(div().fill().truncate().text_color(c.text_faint).children(about))
            .child(Button::icon("close", Icon::Close, "Fermer").key("Échap").on_click(close))
    }

    /// A sentence of the user is an objective as soon as it is written.
    fn own_field(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let written = self.own(cx).is_some();
        let focused = [&self.title, &self.detail].into_iter().any(|input| input.focus_handle(cx).is_focused(window));
        let keep = cx.listener(|this, _: &ClickEvent, window, cx| this.keep(window, cx));
        div()
            .col()
            .flex_none()
            .mx(px(2.))
            .mb(px(8.))
            .pl(px(10.))
            .pr(px(if written { 4. } else { 10. }))
            .rounded(px(8.))
            .bg(c.pane)
            .border_1()
            .border_color(if focused { c.text_faint } else { c.line_strong })
            .child(
                div()
                    .row()
                    .h(px(34.))
                    .gap(px(8.))
                    .child(div().fill().child(Field::new(&self.title, "Objectif").bare()))
                    .when(written, |el| {
                        el.child(
                            Button::new("keep", "Garder")
                                .small()
                                .quiet()
                                .tip("Le proposer aussi aux prochaines reviews")
                                .on_click(keep),
                        )
                    }),
            )
            .when(written, |el| {
                el.child(
                    div()
                        .row()
                        .h(px(34.))
                        .border_t_1()
                        .border_color(c.line)
                        .child(Field::new(&self.detail, "Détail de l’objectif").bare()),
                )
            })
    }

    fn choice(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        on: bool,
        toggle: impl Fn(&mut Self, bool, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let name = name.into();
        let toggle = cx.listener(move |this, on: &bool, _, cx| toggle(this, *on, cx));
        div()
            .row()
            .flex_none()
            .h(px(size::NAV_ROW))
            .gap(px(8.))
            .px(px(8.))
            .child(div().fill().truncate().child(name.clone()))
            .child(Switch::new(id, name, on).on_toggle(move |on, window, cx| toggle(&on, window, cx)))
    }

    fn style(
        &self,
        id: &'static str,
        name: &'static str,
        on: bool,
        set: fn(&mut ReviewSettings, bool),
        cx: &mut Context<Self>,
    ) -> Div {
        self.choice(id, name, on, move |this, on, cx| this.set_style(|review| set(review, on), cx), cx)
    }

    fn side(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let c = *cx.colors();
        let replica = cx.replica();
        let review = replica.settings.review.clone();
        let others = self.others(cx);
        let is_alone = others.is_empty();
        let others: Vec<_> = others
            .into_iter()
            .enumerate()
            .map(|(index, (repo, name))| {
                let on = !self.left_out.contains(&repo);
                self.choice(("repo", index), name, on, move |this, _, cx| this.toggle_repo(&repo, cx), cx)
            })
            .collect();
        let french = |review: &mut ReviewSettings, on: bool| review.language = if on { "fr" } else { "en" }.into();
        div()
            .id("launch-side")
            .flex_none()
            .w(px(SIDE))
            .overflow_y_scroll()
            .border_l_1()
            .border_color(c.line)
            .px(px(6.))
            .pb(px(8.))
            .child(label("Repos lus en plus", div(), cx))
            .children(others)
            .when(is_alone, |el| {
                let text = "Aucun autre repo dans cet espace de travail";
                el.child(div().px(px(8.)).py(px(5.)).text_color(c.text_faint).child(text))
            })
            .child(label("Messages", "pour toutes tes reviews", cx))
            .child(self.style("french", "En français", review.language == "fr", french, cx))
            .child(self.style(
                "conventional",
                "Conventional comments",
                review.conventional,
                |r, on| r.conventional = on,
                cx,
            ))
            .child(self.style("short", "Messages courts", review.short, |r, on| r.short = on, cx))
            .child(self.text_row(cx))
    }

    /// The way to the text for Claude. Nothing else says that this review has its own.
    fn text_row(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let open = cx.listener(|this, _: &ClickEvent, window, cx| this.open_text(window, cx));
        let drop = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.once = None;
            cx.notify();
        });
        let is_own = self.once.is_some();
        let name = if is_own { "Texte changé pour cette review" } else { "Voir le texte envoyé" };
        let arrow = icon(Icon::ChevronRight).size(px(size::ICON_SMALL)).text_color(c.text_faint);
        let row = Row::new("sent").child(div().fill().truncate().child(name)).end(arrow).on_click(open);
        let row = if is_own { row } else { row.text_color(c.text_soft) };
        div()
            .col()
            .mt(px(12.))
            .pt(px(8.))
            .border_t_1()
            .border_color(c.line)
            .child(div().row().gap(px(2.)).child(div().fill().child(row)).when(is_own, |el| {
                el.child(Button::icon("sent-drop", Icon::Restore, "Reprendre le texte habituel").small().on_click(drop))
            }))
            .children(
                self.text_error
                    .clone()
                    .map(|error| div().px(px(8.)).type_small().text_color(c.text_faint).child(error)),
            )
    }

    /// Nothing shows while the limits are low.
    fn cost(&self, objectives: usize, cx: &App) -> Option<impl IntoElement + use<>> {
        let (c, replica) = (*cx.colors(), cx.replica());
        let (name, gauge) = say::high(replica.limits.as_ref()?, replica.settings.alerts.limits)?;
        let reset = gauge.resets_at.map(|at| words::reset(cx.now(), at, cx.zone()));
        Some(
            div()
                .id("cost")
                .test_support()
                .role(Role::Status)
                .row()
                .flex_none()
                .h(px(37.))
                .gap(px(10.))
                .px(px(14.))
                .border_t_1()
                .border_color(c.line)
                .type_small()
                .text_color(c.text_faint)
                .child(
                    div()
                        .flex_none()
                        .text_color(c.signal_text)
                        .child(format!("Limite {name} à {:.0} %", gauge.percent)),
                )
                .child(Meter::new(gauge.percent).width(64.).tone(Tone::Signal))
                .child(div().flex_none().text_color(c.text_soft).child(say::cost(gauge, objectives)))
                .child(div().fill().text_right().truncate().children(reset)),
        )
    }

    fn foot(&self, objectives: usize, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let start = cx.listener(|this, _: &ClickEvent, _, cx| this.launch(cx));
        let note = match objectives {
            0 => "Coche un objectif, ou écris le tien",
            _ => "Rien ne part sur Gitea sans ton clic",
        };
        div()
            .row()
            .flex_none()
            .h(px(FOOT))
            .gap(px(12.))
            .pl(px(13.))
            .pr(px(12.))
            .border_t_1()
            .border_color(c.line)
            .child(div().fill().truncate().type_small().text_color(c.text_faint).child(note))
            .child(
                Button::new("launch", say::launch(objectives))
                    .primary()
                    .key("Entrée")
                    .disabled(objectives == 0)
                    .busy(self.busy)
                    .on_click(start),
            )
    }
}

impl Launch {
    fn choices(&self, dialog: Stateful<Div>, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let objectives = self.objectives(cx).len();
        dialog
            .child(self.head(cx))
            .child(
                div()
                    .flex()
                    .min_h_0()
                    .child(
                        div()
                            .col()
                            .fill()
                            .px(px(6.))
                            .pb(px(9.))
                            .child(label("Que doit prouver Claude ?", div(), cx))
                            .child(self.own_field(window, cx))
                            .child(self.options(window, cx)),
                    )
                    .child(self.side(cx)),
            )
            .children(self.cost(objectives, cx))
            .child(self.foot(objectives, cx))
    }
}

impl Render for Launch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.launch").entered();
        let view = window.viewport_size();
        div()
            .id("launch-view")
            .role(Role::Dialog)
            .aria_label("Lancer une review")
            .floating(cx)
            .type_body()
            .text_color(cx.colors().text)
            .col()
            .w(px(WIDTH))
            .max_w_full()
            .max_h(view.height - px(OUTSIDE))
            .overflow_hidden()
            .capture_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::close))
            .map(|el| match &self.text {
                Some((text, _)) => el.h(px(TEXT)).child(text.clone()),
                None => self.choices(el, window, cx),
            })
    }
}
