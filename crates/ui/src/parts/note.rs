use super::{Dot, Tone, icon};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _, motion,
    pixel::{Drain, DrainFacts, Points, owl::Calm},
    size,
};
use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, Bounds, Div, ElementId, Pixels, SharedString, TestSupportExt as _,
    Window, canvas, div, prelude::*, px, relative,
};
use std::time::Duration;

/// The title of a group, with a count at the end.
pub fn section_title(title: impl Into<SharedString>, end: impl IntoElement, cx: &App) -> Div {
    div().row().justify_between().type_small().text_color(cx.colors().text_faint).child(title.into()).child(end)
}

/// A line at the bottom of its frame that gets shorter until something leaves.
pub(super) fn drain(after: Duration, cx: &App) -> AnyElement {
    let line = div().h_full().bg(cx.colors().text_strong);
    let line = match motion::is_still(cx) {
        true => line.w_full().into_any_element(),
        false => line.with_animation("drain", Animation::new(after), |el, t| el.w(relative(1. - t))).into_any_element(),
    };
    // It stays between the round corners of the frame.
    let edge = px(size::RADIUS_CARD);
    div().absolute().left(edge).right(edge).bottom_0().h(px(2.)).child(line).into_any_element()
}

/// What the message box says above the message: a question for the user, or what Claude does. It never opens over the
/// text that the user reads.
#[derive(IntoElement)]
pub struct Banner {
    id: ElementId,
    mark: Option<AnyElement>,
    text: AnyElement,
    name: SharedString,
    detail: Option<SharedString>,
    actions: Vec<AnyElement>,
    stacked: bool,
    bare: bool,
    soft: bool,
    leaves: Option<Duration>,
}

impl Banner {
    pub fn new(id: impl Into<ElementId>, text: impl IntoElement) -> Self {
        let text = text.into_any_element();
        Self {
            id: id.into(),
            mark: None,
            text,
            name: SharedString::default(),
            detail: None,
            actions: Vec::new(),
            stacked: false,
            bare: false,
            soft: false,
            leaves: None,
        }
    }

    /// The words of the text, for a screen reader.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// What takes the place of the dot that waits for the user.
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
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

    /// Only words, without a mark before them.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Nothing happens now, so the text is quieter.
    pub fn soft(mut self, soft: bool) -> Self {
        self.soft = soft;
        self
    }

    /// A line gets shorter until the action leaves.
    pub fn leaves(mut self, after: Duration) -> Self {
        self.leaves = Some(after);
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
        let detail = self.detail.map(|detail| div().text_color(c.text_soft).child(detail));
        let color = match self.mark {
            _ if self.soft => c.text_soft,
            Some(_) => c.text,
            None => c.text_strong,
        };
        let words = div().text_color(color).child(self.text);
        let words = words.when(self.stacked || self.bare, |el| el.type_row().strong());
        let text = div().col().gap(px(2.)).child(words).children(detail);
        let mark = div().row().justify_center().flex_none().h(px(20.)).map(|slot| match self.mark {
            Some(mark) => slot.child(mark),
            None => slot.w(px(8.)).child(Dot::new(Tone::Signal)),
        });
        let mark = (!self.bare).then_some(mark);
        let frame = div().pl(px(13.)).pr(px(6.)).py(px(6.)).border_b_1().border_color(c.line_strong);
        let banner = if self.stacked {
            frame
                .col()
                .gap(px(10.))
                .py(px(10.))
                .child(div().flex().items_start().gap(px(9.)).children(mark).child(text.fill().pr(px(6.))))
                .child(div().row().flex_wrap().gap(px(6.)).children(self.actions))
        } else {
            frame
                .row()
                .flex_wrap()
                .gap(px(9.))
                .min_h(px(size::BUTTON_TEXT + 13.))
                .children(mark)
                .child(text.flex_1().min_w(px(120.)).mr(px(-9.)))
                .child(div().row().gap(px(6.)).children(self.actions))
        };
        let banner = banner.relative().children(self.leaves.map(|after| drain(after, cx)));
        let banner = banner.id(self.id.clone()).test_support();
        let banner =
            banner.when(!self.name.is_empty(), |el| el.role(gpui_kit::accesskit::Role::Status).aria_label(self.name));
        motion::fade(banner, self.id, cx)
    }
}

/// The width of a toast.
pub const TOAST: f32 = 392.;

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
            .w(px(TOAST))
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

/// What the user just did, on one line at the bottom right, with the button that takes it back.
#[derive(IntoElement)]
pub struct ToastLine {
    id: ElementId,
    text: SharedString,
    lasts: Option<Duration>,
    actions: Vec<AnyElement>,
}

impl ToastLine {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), text: text.into(), lasts: None, actions: Vec::new() }
    }

    /// A bar empties at the bottom of the line while its button can still take the action back.
    pub fn drains(mut self, lasts: Duration) -> Self {
        self.lasts = Some(lasts);
        self
    }
}

/// The bar of a line. It has the width of the line, which is known after the first picture.
fn undo_bar(id: &ElementId, lasts: Duration, window: &mut Window, cx: &mut App) -> Div {
    let key = |name: &'static str| ElementId::from((id.clone(), name));
    let width = window.use_keyed_state(key("width"), cx, |_, _| 0_usize);
    let known = *width.read(cx);
    let measure = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
        let now = f32::from(bounds.size.width) as usize;
        if *width.read(cx) != now {
            let width = width.clone();
            window.defer(cx, move |_, cx| {
                width.update(cx, |width, cx| {
                    *width = now;
                    cx.notify();
                });
            });
        }
    };
    let facts = DrainFacts { width: known, seconds: lasts.as_secs_f32(), color: None };
    let bar = (known > 0).then(|| Points::<Drain>::new(key("drain"), facts));
    let measure = canvas(measure, |_, (), _, _| {}).absolute().size_full();
    // The corners of the line are round.
    let edge = px(size::RADIUS_CARD);
    div().absolute().left(edge).right(edge).bottom_0().h(px(4.)).child(measure).children(bar)
}

impl ParentElement for ToastLine {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for ToastLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let bar = self.lasts.map(|lasts| undo_bar(&self.id, lasts, window, cx));
        let line = div()
            .floating(cx)
            .relative()
            .occlude()
            .row()
            .self_end()
            .max_w(px(470.))
            .min_h(px(38.))
            .py(px(3.))
            .rounded(px(size::RADIUS_CARD))
            .pl(px(14.))
            .pr(px(if self.actions.is_empty() { 14. } else { 6. }))
            .gap(px(8.))
            .child(div().id("text").role(gpui_kit::accesskit::Role::Status).fill().truncate().child(self.text))
            .children(self.actions)
            .children(bar);
        motion::rise(line, self.id, cx)
    }
}

/// The owl over a page with nothing to do. `name` is the title under it.
pub fn calm(name: &SharedString) -> Div {
    div().flex_none().child(Points::<Calm>::new(SharedString::from(format!("calm-{name}")), ()))
}

/// What a list shows when it has nothing: why, and what to do.
#[derive(IntoElement)]
pub struct Empty {
    /// Without an icon, the owl of the app rests over the title.
    icon: Option<Icon>,
    title: SharedString,
    detail: SharedString,
    actions: Vec<AnyElement>,
}

impl Empty {
    pub fn new(icon: Icon, title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        Self { icon: Some(icon), title: title.into(), detail: detail.into(), actions: Vec::new() }
    }

    /// Nothing waits and nothing is wrong.
    pub fn calm(title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        Self { icon: None, title: title.into(), detail: detail.into(), actions: Vec::new() }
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
            .child(match self.icon {
                Some(glyph) => icon(glyph).text_color(c.text_faint).mb(px(6.)).into_any_element(),
                None => calm(&self.title).mb(px(10.)).into_any_element(),
            })
            .child(div().strong().child(self.title))
            .child(div().max_w(px(380.)).text_color(c.text_faint).child(self.detail))
            .when(!self.actions.is_empty(), |el| el.child(div().row().gap(px(8.)).mt(px(12.)).children(self.actions)))
    }
}
