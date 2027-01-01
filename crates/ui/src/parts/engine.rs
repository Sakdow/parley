//! The line over a page while the engine does not answer, and the card that it becomes when the engine does not come
//! back.

use crate::{
    Layout as _, Tokens as _, Type as _,
    pixel::{EngineFacts, EngineRing, Points},
    size,
};
use gpui_kit::{AnyElement, App, Div, SharedString, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px};

const LINE: f32 = 40.;
/// The end of the log scrolls in this height.
const LOG: f32 = 6.5 * size::CODE_LINE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineStand {
    /// It stopped, and it starts again.
    Stopped,
    /// It does not start. The line is a card.
    Down,
    /// It answers again.
    Back,
}

#[derive(IntoElement)]
pub struct EngineLine {
    stand: EngineStand,
    title: SharedString,
    detail: SharedString,
    part: f32,
    round: bool,
    why: Option<SharedString>,
    log: Vec<SharedString>,
    actions: Vec<AnyElement>,
}

impl EngineLine {
    pub fn new(stand: EngineStand, title: impl Into<SharedString>, detail: impl Into<SharedString>) -> Self {
        Self {
            stand,
            title: title.into(),
            detail: detail.into(),
            part: 1.,
            round: false,
            why: None,
            log: Vec::new(),
            actions: Vec::new(),
        }
    }

    /// The part of the line that is on the screen, from 0 to 1. The page goes down with it.
    pub fn part(mut self, part: f32) -> Self {
        self.part = part;
        self
    }

    /// The left corner of the page is round.
    pub fn round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }

    /// The reason that the engine gave.
    pub fn why(mut self, why: Option<impl Into<SharedString>>) -> Self {
        self.why = why.map(Into::into);
        self
    }

    /// The last lines of the log.
    pub fn log(mut self, lines: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.log.extend(lines.into_iter().map(Into::into));
        self
    }
}

impl ParentElement for EngineLine {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for EngineLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let color = if self.stand == EngineStand::Back { c.added } else { c.removed };
        let (back, edge) = (color.opacity(0.13), color.opacity(0.45));
        let facts = EngineFacts { color, turns: self.stand == EngineStand::Stopped };
        let line = div()
            .row()
            .flex_none()
            .w_full()
            .h(px(LINE))
            .pl(px(18.))
            .pr(px(10.))
            .gap(px(10.))
            .child(Points::<EngineRing>::new("engine-ring", facts))
            .child(div().flex_none().strong().text_color(c.text_strong).child(self.title.clone()))
            .child(div().fill().truncate().text_color(c.text_soft).child(self.detail.clone()))
            .children(self.actions);
        let why = self.why.map(|why| {
            div().id("engine-why").test_support().aria_label(why.clone()).text_color(c.text).line_clamp(3).child(why)
        });
        let log = (!self.log.is_empty()).then(|| log(self.log, cx));
        let is_card = why.is_some() || log.is_some();
        let body = is_card
            .then(|| div().col().w_full().gap(px(8.)).pl(px(44.)).pr(px(18.)).pb(px(14.)).children(why).children(log));
        let role = if self.stand == EngineStand::Down { Role::Alert } else { Role::Status };
        div()
            .id("engine-line")
            .test_support()
            .role(role)
            .aria_label(self.title)
            .flex_none()
            .w_full()
            .overflow_hidden()
            .when(self.part < 1., |el| el.h(px((LINE * self.part).round())))
            .child(
                div()
                    .col()
                    .w_full()
                    .mt(px((LINE * (self.part - 1.)).round()))
                    .bg(back)
                    .border_b_1()
                    .border_color(edge)
                    .when(self.round, |el| el.rounded_tl(px(size::RADIUS_CARD)))
                    .type_body()
                    .child(line)
                    .children(body),
            )
    }
}

fn log(lines: Vec<SharedString>, cx: &App) -> impl IntoElement + use<> {
    let c = *cx.colors();
    let line = |line: SharedString| -> Div { div().w_full().child(line) };
    div()
        .id("engine-log")
        .test_support()
        .aria_label("The end of the log")
        .col()
        .w_full()
        .max_h(px(LOG))
        .overflow_y_scroll()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(size::RADIUS))
        .bg(c.pane)
        .type_code()
        .text_color(c.text_soft)
        .children(lines.into_iter().map(line))
}
