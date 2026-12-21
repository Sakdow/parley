use super::{Launch, say};
use crate::{client::Ask as _, words};
use gpui_kit::accesskit::Role;
use protocol::ReviewSettings;
use ui::prelude::*;

const WIDTH: f32 = 760.;
const HEAD: f32 = 45.;
const FOOT: f32 = 45.;
const SIDE: f32 = 280.;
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
            .child(div().flex_none().strong().child("Start review"))
            .child(div().fill().truncate().text_color(c.text_faint).children(about))
            .child(Button::icon("close", Icon::Close, "Close").key("Esc").on_click(close))
    }

    /// A field in a box. The border darkens while the field has the keyboard.
    fn field(&self, id: &'static str, focused: bool, field: impl IntoElement, cx: &App) -> AnyElement {
        let c = *cx.colors();
        div()
            .id(id)
            .test_support()
            .flex_none()
            .mx(px(2.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(8.))
            .bg(c.pane)
            .border_1()
            .border_color(if focused { c.text_faint } else { c.line_strong })
            .child(field)
            .into_any_element()
    }

    /// What the app gives Claude before it starts. The user does not write it.
    fn given(&self, cx: &App) -> Div {
        let c = *cx.colors();
        let line = |text: &'static str| {
            div()
                .row()
                .gap(px(8.))
                .child(icon(Icon::Check).size(px(size::ICON_SMALL)).text_color(c.text_faint))
                .child(text)
        };
        div()
            .col()
            .gap(px(6.))
            .px(px(8.))
            .text_color(c.text_soft)
            .child(line("The diff, the map of the repo and the CI"))
            .child(line("Every comment and review on the PR"))
            .child(line("A throwaway copy to run the code"))
    }

    fn form(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let focused = |handle: FocusHandle| handle.is_focused(window);
        let intent = detail_area(&self.intent, "Intent");
        let intent = self.field("launch-intent", focused(self.intent.focus_handle(cx)), intent, cx);
        let focus = Field::new(&self.focus, "Focus").bare();
        let focus = self.field("launch-focus", focused(self.focus.focus_handle(cx)), focus, cx);
        div()
            .col()
            .fill()
            .px(px(10.))
            .pb(px(18.))
            .child(label("Intent", "optional", cx))
            .child(intent)
            .child(label("Focus", "optional", cx))
            .child(focus)
            .child(label("Claude starts from", div(), cx).pt(px(22.)))
            .child(self.given(cx))
            .children(
                self.last_pass(cx)
                    .map(|drafts| {
                        let end = if drafts > 0 { words::count(drafts, "draft") } else { String::new() };
                        let fresh = |this: &mut Self, on, cx: &mut Context<Self>| {
                            this.fresh = on;
                            cx.notify();
                        };
                        [
                            label("Last pass", end, cx).pt(px(22.)),
                            self.choice("fresh", "Start from scratch", self.fresh, fresh, cx),
                        ]
                    })
                    .into_iter()
                    .flatten(),
            )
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
            .child(label("Extra repos", div(), cx))
            .children(others)
            .when(is_alone, |el| {
                let text = "No other repo in this workspace";
                el.child(div().px(px(8.)).py(px(5.)).text_color(c.text_faint).child(text))
            })
            .child(label("Messages", "for all your reviews", cx))
            .child(self.style("french", "In French", review.language == "fr", french, cx))
            .child(self.style(
                "conventional",
                "Conventional comments",
                review.conventional,
                |r, on| r.conventional = on,
                cx,
            ))
            .child(self.style("short", "Short messages", review.short, |r, on| r.short = on, cx))
    }

    /// Nothing shows while the limits are low.
    fn cost(&self, cx: &App) -> Option<impl IntoElement + use<>> {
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
                    div().flex_none().text_color(c.signal_text).child(format!("{name} limit at {:.0}%", gauge.percent)),
                )
                .child(Meter::new(gauge.percent).width(64.).tone(Tone::Signal))
                .child(div().flex_none().text_color(c.text_soft).child(say::cost(gauge)))
                .child(div().fill().text_right().truncate().children(reset)),
        )
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let start = cx.listener(|this, _: &ClickEvent, _, cx| this.launch(cx));
        let note = say::foot(self.fresh, self.last_pass(cx).unwrap_or_default());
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
            .child(Button::new("launch", "Start review").primary().key("Ctrl Enter").busy(self.busy).on_click(start))
    }
}

impl Render for Launch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.launch").entered();
        let view = window.viewport_size();
        div()
            .id("launch-view")
            .role(Role::Dialog)
            .aria_label("Start review")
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
            .child(self.head(cx))
            .child(div().flex().min_h_0().child(self.form(window, cx)).child(self.side(cx)))
            .children(self.cost(cx))
            .child(self.foot(cx))
    }
}
