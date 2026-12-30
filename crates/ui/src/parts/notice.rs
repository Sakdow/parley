//! A card at the bottom of the sidebar: what happened outside the page, and what to do about it.

use super::{Dot, Tone};
use crate::{Layout as _, Tokens as _, Type as _, motion, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};

type OnOpen = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Notice {
    id: ElementId,
    kind: SharedString,
    title: SharedString,
    detail: Option<SharedString>,
    end: Option<SharedString>,
    mark: Option<AnyElement>,
    open: Option<OnOpen>,
    actions: Vec<AnyElement>,
}

impl Notice {
    /// `kind` says what happened, in two to four words. `title` names the subject.
    pub fn new(id: impl Into<ElementId>, kind: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind: kind.into(),
            title: title.into(),
            detail: None,
            end: None,
            mark: None,
            open: None,
            actions: Vec::new(),
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The notice waits for the user.
    pub fn asks(self) -> Self {
        self.mark(Dot::new(Tone::Signal))
    }

    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// The notices behind this one.
    pub fn more(mut self, count: usize) -> Self {
        self.end = (count > 0).then(|| format!("{count} more").into());
        self
    }

    /// A click on the text shows the subject.
    pub fn on_open(mut self, open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.open = Some(Box::new(open));
        self
    }
}

impl ParentElement for Notice {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let end = self.end.map(|end| div().flex_none().text_color(c.text_faint).child(end));
        let kind = div()
            .row()
            .gap(px(8.))
            .type_small()
            .text_color(c.text_soft)
            .children(self.mark)
            .child(div().fill().truncate().child(self.kind.clone()))
            .children(end);
        let detail = self.detail.map(|detail| div().type_small().text_color(c.text_faint).child(detail));
        let text = div()
            .id("notice-text")
            .col()
            .pt(px(3.))
            .child(div().strong().text_color(c.text_strong).line_clamp(3).child(self.title.clone()))
            .children(detail);
        let text = match self.open {
            Some(open) => text
                .role(Role::Button)
                .aria_label(self.title)
                .tab_index(0)
                .cursor_pointer()
                .hover(move |s| s.opacity(0.85))
                .focus_visible(move |s| s.text_color(c.link))
                .on_click(open),
            None => text,
        };
        let card = div()
            .id("notice")
            .test_support()
            .role(Role::Status)
            .aria_label(self.kind)
            .occlude()
            .col()
            .flex_none()
            .w_full()
            .pt(px(10.))
            .pb(px(8.))
            .pl(px(12.))
            .pr(px(10.))
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .type_body()
            .text_color(c.text)
            .child(kind)
            .child(text)
            .when(!self.actions.is_empty(), |card| {
                card.child(div().row().flex_wrap().gap(px(4.)).pt(px(8.)).children(self.actions))
            });
        motion::fade(card, self.id, cx)
    }
}
