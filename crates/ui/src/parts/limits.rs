//! The limits of the plan, in the header and at the top of their panel.

use super::context::{DROP_SIDE, DROP_TOP};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _, Waves, icon,
    pixel::{Coin, Gauge, GaugeFacts, Limit, NightSea, Points},
    size,
};
use gpui_kit::{
    AnyElement, App, Corners, Div, SharedString, Stateful, TestSupportExt as _, Window, accesskit,
    base::ObservedElement, div, prelude::*, px,
};

/// The width of a gauge in the panel, in points.
pub const LIMIT_WIDE: usize = 288;

/// A limit in the header: its name, its gauge on the line of the text, then how full it is or what it does to the work.
#[derive(IntoElement)]
pub struct LimitMark {
    name: &'static str,
    gauge: GaugeFacts,
    text: SharedString,
    coin: Option<u64>,
    news: bool,
}

impl LimitMark {
    pub fn new(name: &'static str, gauge: GaugeFacts, text: impl Into<SharedString>) -> Self {
        Self { name, gauge, text: text.into(), coin: None, news: false }
    }

    /// The credits pay, and this is what they paid. The coin turns when the amount changes.
    pub fn coin(mut self, amount: Option<u64>) -> Self {
        self.coin = amount;
        self
    }

    /// The text is good news, for a short time.
    pub fn news(mut self, news: bool) -> Self {
        self.news = news;
        self
    }
}

impl RenderOnce for LimitMark {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let is_hot = self.gauge.is_high || self.gauge.limit.is_reached();
        // The points that jump out of the bar take more place over it than under it.
        let lift = (self.gauge.under() - self.gauge.over()) / 2.;
        let gauge = Points::<Gauge>::new("gauge", self.gauge);
        let coin = self.coin.map(|amount| Points::<Coin>::new("coin", amount));
        div()
            .id(self.name)
            .row()
            .flex_none()
            .gap(px(8.))
            .when(is_hot, |el| el.text_color(c.signal_text))
            .when(self.news, |el| el.text_color(c.text_strong))
            .child(self.name)
            .child(div().flex_none().relative().top(px(lift)).child(gauge))
            .child(div().row().flex_none().gap(px(6.)).children(coin).child(self.text))
    }
}

/// The button of the top bar that holds the limits and opens their panel.
pub fn limit_marks(spoken: impl Into<SharedString>, marks: Vec<LimitMark>, cx: &App) -> ObservedElement<Stateful<Div>> {
    let c = *cx.colors();
    div()
        .id("limits")
        .test_support()
        .role(accesskit::Role::Button)
        .aria_label(spoken)
        .tab_index(0)
        .row()
        .flex_none()
        .gap(px(18.))
        .h(px(size::BUTTON))
        .px(px(8.))
        .rounded(px(size::RADIUS))
        .type_small()
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.bg(c.raised).text_color(c.text))
        .focus_visible(move |s| s.bg(c.raised))
        .children(marks)
}

/// What the panel of the limits holds, as wide as its gauges. The panel scrolls when the window is too low for it.
pub fn limits_body() -> Div {
    // The border of the card takes a point on each side.
    div().col().flex_none().mx(px(-1.))
}

/// A limit in the panel: its name and how full it is, its gauge, then when it starts again.
pub fn limit_gauge(
    name: &'static str,
    gauge: GaugeFacts,
    end: impl Into<SharedString>,
    note: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let c = *cx.colors();
    let ink = if gauge.is_high || gauge.limit.is_reached() { c.signal_text } else { c.text_strong };
    let head = div()
        .row()
        .justify_between()
        .child(div().strong().text_color(c.text_strong).child(name))
        .child(div().text_color(ink).child(end.into()));
    let bar = div().mt(px(6. - gauge.over())).mb(px(3. - gauge.under())).child(Points::<Gauge>::new("gauge", gauge));
    let note = div().type_small().text_color(c.text_faint).child(note.into());
    div().id(name).col().flex_none().pb(px(12.)).child(head).child(bar).child(note)
}

/// The top of the panel while a limit holds the work: the owl over the sea, then what happens in two lines.
pub fn limit_scene(limit: Limit, title: impl Into<SharedString>, text: impl Into<SharedString>, cx: &App) -> Div {
    let c = *cx.colors();
    let (title, text) = (title.into(), text.into());
    let round = px(size::RADIUS_FLOATING);
    let corners = Corners { top_left: round, top_right: round, bottom_left: px(0.), bottom_right: px(0.) };
    // The picture goes under the border of the card.
    let sea = div()
        .flex_none()
        .mx(px(-DROP_SIDE))
        .mt(px(-DROP_TOP - 1.))
        .mb(px(12.))
        .rounded_t(round)
        .bg(c.window)
        .child(Points::<NightSea>::new("night-sea", limit).corners(corners));
    let words = div()
        .id("limits-state")
        .test_support()
        .role(accesskit::Role::Status)
        .aria_label(format!("{title}. {text}"))
        .col()
        .flex_none()
        .gap(px(2.))
        .mb(px(14.))
        .pb(px(14.))
        .border_b_1()
        .border_color(c.line)
        .child(div().type_title().text_color(c.text_strong).child(title))
        .child(div().text_color(c.text_soft).child(text));
    div().col().flex_none().child(sea).child(words)
}

/// The end of a turn that a limit stopped. `held`: Claude goes on alone, so the sign of its work waits.
pub fn limit_note(
    id: (&'static str, usize),
    text: impl Into<SharedString>,
    held: bool,
    acts: Vec<AnyElement>,
    cx: &App,
) -> ObservedElement<Stateful<Div>> {
    let text = text.into();
    let sign = match held {
        true => Waves::new().held(true).into_any_element(),
        false => icon(Icon::Clock).size(px(size::ICON_SMALL)).into_any_element(),
    };
    div()
        .id(id)
        .test_support()
        .aria_label(text.clone())
        .row()
        .gap(px(8.))
        .min_h(px(24.))
        .text_color(cx.colors().text_faint)
        .child(sign)
        .child(div().fill().child(text))
        .children(acts)
}
