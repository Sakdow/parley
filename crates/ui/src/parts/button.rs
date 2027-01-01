use super::{OnClick, Waves, icon, key_hint, tip};
use crate::{Icon, Tokens as _, Type as _, size};
use gpui_kit::{
    App, ClickEvent, ElementId, MouseButton, SharedString, TestSupportExt as _, Window, div, prelude::*, px,
};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Outline,
    Quiet,
    Primary,
    Round,
}

/// An action. A screen has at most one `primary` button.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    name: SharedString,
    icon: Option<Icon>,
    after: Option<Icon>,
    key: Option<SharedString>,
    tip: Option<SharedString>,
    kind: Kind,
    small: bool,
    fine: bool,
    light: bool,
    selected: bool,
    disabled: bool,
    busy: bool,
    tab_stop: bool,
    at_rest: bool,
    keeps_keyboard: bool,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        Self {
            id: id.into(),
            name: label.clone(),
            label: Some(label),
            icon: None,
            after: None,
            key: None,
            tip: None,
            kind: Kind::Outline,
            small: false,
            fine: false,
            light: false,
            selected: false,
            disabled: false,
            busy: false,
            tab_stop: true,
            at_rest: false,
            keeps_keyboard: false,
            on_click: None,
        }
    }

    /// A button with only an icon. The name goes to the tooltip and to the screen reader.
    pub fn icon(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        let name = name.into();
        Self { label: None, icon: Some(icon), tip: Some(name.clone()), kind: Kind::Quiet, ..Self::new(id, name) }
    }

    /// The round button that sends.
    pub fn round(id: impl Into<ElementId>, icon: Icon, name: impl Into<SharedString>) -> Self {
        Self { kind: Kind::Round, ..Self::icon(id, icon, name) }
    }

    /// The round button has nothing to send yet, so it stays gray.
    pub fn at_rest(mut self, at_rest: bool) -> Self {
        self.at_rest = at_rest;
        self
    }

    pub fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }

    /// No edge. For an action that is less important than the one beside it.
    pub fn quiet(mut self) -> Self {
        self.kind = Kind::Quiet;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// The icon has the size of a small text, for a button beside one.
    pub fn fine(mut self) -> Self {
        self.fine = true;
        self
    }

    /// The text is a value and not an action, so it has a normal weight.
    pub fn light(mut self) -> Self {
        self.light = true;
        self
    }

    pub fn before(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn after(mut self, icon: Icon) -> Self {
        self.after = Some(icon);
        self
    }

    /// The key that does the same action. Without a label, it goes to the tooltip.
    pub fn key(mut self, key: impl Into<SharedString>) -> Self {
        self.key = Some(key.into());
        self
    }

    pub fn tip(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = Some(text.into());
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A click leaves the keyboard where it is, such as in the search of the page.
    pub fn keeps_keyboard(mut self) -> Self {
        self.keeps_keyboard = true;
        self
    }

    /// A button that opens a menu. The open menu takes the place of the tooltip.
    pub fn opens(mut self, is_open: bool) -> Self {
        self.selected = is_open;
        self.tip = self.tip.filter(|_| !is_open);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The Tab key passes over the button, as over the buttons that the system puts on a window.
    pub fn no_tab_stop(mut self) -> Self {
        self.tab_stop = false;
        self
    }

    /// The action runs. The button keeps its width and ignores a second click.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    /// For a button whose row goes away with the click. The second press of a double click is on the next row, so it
    /// does nothing.
    pub fn on_one_click(self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click(move |event, window, cx| {
            if event.click_count() < 2 {
                action(event, window, cx);
            }
        })
    }
}

impl RenderOnce for Button {
    fn render(mut self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        if self.label.is_none()
            && let (Some(tip), Some(key)) = (&self.tip, &self.key)
        {
            self.tip = Some(format!("{tip}  {key}").into());
        }
        let only_icon = self.label.is_none();
        let height = match (self.small, only_icon) {
            (true, _) => size::BUTTON_SMALL,
            (false, true) => size::BUTTON,
            (false, false) => size::BUTTON_TEXT,
        };
        let stopped = self.disabled || self.busy;
        let (text, back, edge) = match self.kind {
            Kind::Outline => (c.text_strong, None, c.line_strong),
            Kind::Quiet => (c.text_soft, None, c.line_strong.opacity(0.)),
            Kind::Round if self.at_rest => (c.text_soft, Some(c.active), c.active),
            Kind::Primary | Kind::Round => (c.on_inverse, Some(c.inverse), c.inverse),
        };
        let hover = back.map_or(c.hover, |back| back.opacity(0.88));
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(self.name.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .h(px(height))
            .when_else(only_icon, |el| el.w(px(height)), |el| el.px(px(if self.small { 9. } else { 11. })))
            .when_else(self.kind == Kind::Round, |el| el.rounded_full(), |el| el.rounded(px(size::RADIUS)))
            .border_1()
            .border_color(edge)
            .whitespace_nowrap()
            .text_color(text)
            .when(matches!(self.kind, Kind::Primary | Kind::Outline) && !self.light, |el| el.strong())
            .when_some(back, |el, back| el.bg(back))
            .when(self.selected, |el| el.bg(c.active).text_color(c.text_strong))
            .when(self.disabled, |el| el.opacity(0.45))
            .when(!stopped, |el| el.cursor_pointer().hover(move |s| s.bg(hover)).active(|s| s.opacity(0.75)))
            .when(self.tab_stop && !self.disabled, |el| el.tab_index(0))
            .when(self.keeps_keyboard, |el| {
                el.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            })
            .focus_visible(move |s| s.border_color(c.text_strong))
            .when(self.busy, |el| el.child(Waves::new()))
            .when(!self.busy, |el| {
                let size = if self.fine { 13. } else { size::ICON };
                el.children(self.icon.map(|glyph| icon(glyph).size(px(size))))
            })
            .children(self.label)
            .children(self.after.map(|i| icon(i).size(px(13.)).text_color(c.text_faint)))
            .children(self.key.filter(|_| !only_icon).map(|key| {
                let hint = key_hint(key, cx);
                if back.is_some() { hint.text_color(text.opacity(0.65)) } else { hint }
            }))
            .when_some(self.tip, |el, text| el.tooltip(tip(text)))
            .when_some(self.on_click.filter(|_| !stopped), |el, action| {
                el.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx)
                })
            })
    }
}
