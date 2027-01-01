//! The choice of the theme: a small picture of the app in each light.

use super::{OnClick, sign::ring};
use crate::{
    Layout as _, Tokens as _, Type as _,
    pixel::{Lit, Miniature, Points},
    size,
};
use gpui_kit::{
    App, ClickEvent, Corners, Div, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct ThemeCard {
    id: ElementId,
    name: SharedString,
    lit: Lit,
    picked: bool,
    on_click: Option<OnClick>,
}

impl ThemeCard {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, lit: Lit) -> Self {
        Self { id: id.into(), name: name.into(), lit, picked: false, on_click: None }
    }

    pub fn picked(mut self, picked: bool) -> Self {
        self.picked = picked;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for ThemeCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (picked, corner) = (self.picked, px(size::RADIUS));
        let rings =
            if picked { vec![ring(c.text_strong, 4.), ring(c.pane, 2.)] } else { vec![ring(c.line_strong, 1.)] };
        let picture = Points::<Miniature>::new((self.id.clone(), "picture"), self.lit).corners(Corners::all(corner));
        div()
            .id(self.id)
            .test_support()
            .role(Role::RadioButton)
            .aria_label(self.name.clone())
            .aria_selected(picked)
            .tab_index(0)
            .col()
            .items_center()
            .gap(px(6.))
            .p(px(4.))
            .cursor_pointer()
            .group("theme")
            .child(
                div()
                    .rounded(corner)
                    .shadow(rings)
                    .when(!picked, |el| el.group_hover("theme", move |s| s.shadow(vec![ring(c.text_soft, 1.)])))
                    .child(picture),
            )
            .child(
                div()
                    .type_small()
                    .text_color(if picked { c.text_strong } else { c.text_soft })
                    .when(picked, |el| el.strong())
                    .child(self.name),
            )
            .focus_visible(move |s| s.text_decoration_1().text_decoration_color(c.text_strong))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The cards side by side.
pub fn theme_cards(cards: impl IntoIterator<Item = ThemeCard>) -> Div {
    div().flex().flex_wrap().gap(px(14.)).pt(px(8.)).children(cards)
}
