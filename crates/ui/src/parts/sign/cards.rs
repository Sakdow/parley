//! The choice of a banner: each card is the real banner, with its motion.

use super::{BannerLife, Emblem, Sign, banner};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _, icon,
    parts::{
        On, OnClick,
        slider::{Drag, drag_area},
    },
    size,
};
use gpui_kit::{
    AnyElement, App, BoxShadow, ClickEvent, ElementId, KeyDownEvent, SharedString, TestSupportExt as _, Window,
    accesskit::Role, div, point, prelude::*, px,
};
use std::rc::Rc;

/// The space between two cards.
const GAP: f32 = 16.;

/// Where the user puts their picture in its card, in points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    pub x: i16,
    pub y: i16,
    /// The user released it, or used a key.
    pub done: bool,
}

/// A banner that the user can choose, with the name of its workspace on it.
#[derive(IntoElement)]
pub struct BannerCard {
    id: ElementId,
    sign: Sign,
    name: SharedString,
    picked: bool,
    on_click: Option<OnClick>,
    on_move: Option<On<Moved>>,
}

impl BannerCard {
    /// `sign` is the sign that the choice gives.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, sign: Sign) -> Self {
        Self { id: id.into(), sign, name: name.into(), picked: false, on_click: None, on_move: None }
    }

    pub fn picked(mut self, picked: bool) -> Self {
        self.picked = picked;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    /// The user drags the picture in the card, or moves it with the arrow keys: one point, or ten with Shift.
    pub fn on_move(mut self, action: impl Fn(Moved, &mut Window, &mut App) + 'static) -> Self {
        self.on_move = Some(Rc::new(action));
        self
    }
}

fn arrow(event: &KeyDownEvent) -> Option<(i16, i16)> {
    let step = if event.keystroke.modifiers.shift { 10 } else { 1 };
    Some(match event.keystroke.key.as_str() {
        "left" => (-step, 0),
        "right" => (step, 0),
        "up" => (0, -step),
        "down" => (0, step),
        _ => return None,
    })
}

/// A sharp line around a card, `far` pixels from its edge.
pub(in crate::parts) fn ring(color: gpui_kit::Hsla, far: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.), px(0.)), blur_radius: px(0.), spread_radius: px(far), inset: false }
}

impl RenderOnce for BannerCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let picked = self.picked;
        let rings =
            if picked { vec![ring(c.text_strong, 4.), ring(c.pane, 2.)] } else { vec![ring(c.line_strong, 1.)] };
        let life = BannerLife { moves: true, lost: false };
        let shown = banner(&self.id, &self.sign, life, size::RADIUS_CARD, window, cx);
        let at = self.sign.band_image.as_ref().map_or((0, 0), |image| (image.x, image.y));
        let drag = self.on_move.clone().map(|on_move| {
            let follow = move |drag: Drag<(i16, i16)>, window: &mut Window, cx: &mut App| {
                let far = drag.at - drag.pressed;
                let add = |start: i16, far: gpui_kit::Pixels| start.saturating_add(f32::from(far).round() as i16);
                let (x, y) = (add(drag.start.0, far.x), add(drag.start.1, far.y));
                on_move(Moved { x, y, done: drag.done }, window, cx);
            };
            drag_area((self.id.clone(), "held"), at, follow, window, cx)
        });
        let label = div()
            .absolute()
            .left(px(16.))
            .right(px(16.))
            .top(px(16.))
            .row()
            .gap(px(13.))
            .text_color(c.text_strong)
            .child(Emblem::new(&self.sign).size(size::EMBLEM))
            .child(div().fill().truncate().strong().child(self.sign.name.clone()));
        let caption = div()
            .row()
            .gap(px(6.))
            .h(px(28.))
            .pt(px(4.))
            .px(px(2.))
            .text_color(if picked { c.text_strong } else { c.text_soft })
            .when(picked, |el| el.strong().child(icon(Icon::Check).size(px(size::ICON_SMALL))))
            .child(self.name.clone());
        div()
            .id(self.id)
            .test_support()
            .role(Role::RadioButton)
            .aria_label(self.name)
            .aria_selected(picked)
            .tab_index(0)
            .col()
            .w(px(size::SIDEBAR))
            .cursor_pointer()
            .group("card")
            .child(
                div()
                    .relative()
                    .h(px(size::BAND))
                    .rounded(px(size::RADIUS_CARD))
                    .overflow_hidden()
                    .bg(c.banner())
                    .shadow(rings)
                    .when(!picked, |el| el.group_hover("card", move |s| s.shadow(vec![ring(c.text_soft, 1.)])))
                    .children(shown)
                    .child(label)
                    .children(drag),
            )
            .child(caption)
            .focus_visible(move |s| s.text_decoration_1().text_decoration_color(c.text_strong))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
            .when_some(self.on_move, |el, on_move| {
                el.cursor_grab().on_key_down(move |event, window, cx| {
                    let Some((x, y)) = arrow(event) else { return };
                    cx.stop_propagation();
                    let (x, y) = (at.0.saturating_add(x), at.1.saturating_add(y));
                    on_move(Moved { x, y, done: true }, window, cx);
                })
            })
    }
}

/// The empty card at the end, which asks for a picture of the user.
pub fn banner_add(
    id: impl Into<ElementId>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let c = *cx.colors();
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label("Your picture")
        .tab_index(0)
        .w(px(size::SIDEBAR))
        .h(px(size::BAND))
        .col()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(size::RADIUS_CARD))
        .border_1()
        .border_dashed()
        .border_color(c.line_strong)
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.border_color(c.text_soft).text_color(c.text_strong))
        .focus_visible(move |s| s.border_color(c.text_strong))
        .child(icon(Icon::Plus))
        .child("Your picture")
        .on_click(on_click)
        .into_any_element()
}

/// The cards side by side, on two columns if the page has room for them.
pub fn banner_cards(cards: impl IntoIterator<Item = AnyElement>) -> gpui_kit::Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(GAP))
        .gap_y(px(14.))
        .pt(px(6.))
        .max_w(px(size::SIDEBAR * 2. + GAP))
        .children(cards)
}
