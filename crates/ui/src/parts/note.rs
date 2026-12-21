use super::{Dot, Tone, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, motion, size};
use gpui_kit::{AnyElement, App, Div, ElementId, SharedString, Window, div, prelude::*, px};

/// The title of a group, with a count at the end.
pub fn section_title(title: impl Into<SharedString>, end: impl IntoElement, cx: &App) -> Div {
    div().row().justify_between().type_small().text_color(cx.colors().text_faint).child(title.into()).child(end)
}

/// A question above the composer. It never opens over the text that the user reads.
#[derive(IntoElement)]
pub struct Banner {
    id: ElementId,
    text: AnyElement,
    detail: Option<SharedString>,
    actions: Vec<AnyElement>,
    stacked: bool,
}

impl Banner {
    pub fn new(id: impl Into<ElementId>, text: impl IntoElement) -> Self {
        Self { id: id.into(), text: text.into_any_element(), detail: None, actions: Vec::new(), stacked: false }
    }

    /// A line under the text, in a quieter color: why the question comes.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The text takes the whole width and the actions go below it. For a text of more than one line.
    pub fn stacked(mut self) -> Self {
        self.stacked = true;
        self
    }
}

impl ParentElement for Banner {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for Banner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let detail = self.detail.map(|detail| div().type_small().text_color(c.text_soft).child(detail));
        let text = div().col().gap(px(4.)).child(self.text).children(detail);
        let frame = div()
            .pt(px(10.))
            .pb(px(22.))
            .pl(px(12.))
            .pr(px(8.))
            .mb(px(-12.))
            .border_1()
            .border_color(c.line_strong)
            .rounded_t(px(size::RADIUS_CARD))
            .bg(c.pane);
        let banner = if self.stacked {
            frame
                .col()
                .gap(px(10.))
                .child(
                    div()
                        .row()
                        .items_start()
                        .gap(px(8.))
                        .child(div().h(px(20.)).flex().items_center().child(Dot::new(Tone::Signal)))
                        .child(text.flex_1().min_w(px(0.))),
                )
                .child(div().row().justify_end().gap(px(8.)).children(self.actions))
        } else {
            frame
                .row()
                .flex_wrap()
                .gap(px(8.))
                .child(Dot::new(Tone::Signal))
                .child(text.flex_1().min_w(px(120.)))
                .children(self.actions)
        };
        motion::fade(banner, self.id, cx)
    }
}

/// An event from another place of the app, at the bottom right.
#[derive(IntoElement)]
pub struct Toast {
    id: ElementId,
    tone: Tone,
    title: SharedString,
    detail: SharedString,
    actions: Vec<AnyElement>,
}

impl Toast {
    pub fn new(
        id: impl Into<ElementId>,
        tone: Tone,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> Self {
        Self { id: id.into(), tone, title: title.into(), detail: detail.into(), actions: Vec::new() }
    }
}

impl ParentElement for Toast {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for Toast {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let toast = div()
            .floating(cx)
            .occlude()
            .col()
            .gap(px(8.))
            .w(px(392.))
            .pt(px(12.))
            .pb(px(8.))
            .pl(px(14.))
            .pr(px(8.))
            .child(
                div().flex().items_start().gap(px(10.)).child(div().pt(px(7.)).child(Dot::new(self.tone))).child(
                    div()
                        .col()
                        .fill()
                        .child(div().strong().child(self.title))
                        .child(div().type_small().text_color(c.text_soft).child(self.detail)),
                ),
            )
            .when(!self.actions.is_empty(), |el| {
                el.child(div().row().justify_end().gap(px(6.)).children(self.actions))
            });
        motion::rise(toast, self.id, cx)
    }
}

/// What a list shows when it has nothing: why, and what to do.
#[derive(IntoElement)]
pub struct Empty {
    icon: Icon,
    title: SharedString,
    detail: SharedString,
    actions: Vec<AnyElement>,
}

impl Empty {
    pub fn new(icon: Icon, title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        Self { icon, title: title.into(), detail: detail.into(), actions: Vec::new() }
    }
}

impl ParentElement for Empty {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for Empty {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .col()
            .items_center()
            .justify_center()
            .size_full()
            .gap(px(4.))
            .p(px(32.))
            .text_center()
            .child(icon(self.icon).text_color(c.text_faint).mb(px(6.)))
            .child(div().strong().child(self.title))
            .child(div().max_w(px(380.)).text_color(c.text_faint).child(self.detail))
            .when(!self.actions.is_empty(), |el| el.child(div().row().gap(px(8.)).mt(px(12.)).children(self.actions)))
    }
}
