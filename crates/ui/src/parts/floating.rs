use super::{OnClick, icon, key_hint};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    Anchor, Anchored, AnyElement, AnyView, App, ClickEvent, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton,
    Pixels, Point, Render, SharedString, TestSupportExt as _, Window, anchored, deferred, div, prelude::*, px,
};
use std::rc::Rc;

/// Where a menu opens from its button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Below,
    BelowRight,
    Above,
    AboveRight,
}

/// Shows an element over the window, against its parent. The parent needs a `relative` position.
///
/// A click outside only closes it. If the click also reached the button below, that button opened the
/// menu again.
/// A button and the menu that it opens, which floats from it.
pub fn with_menu(button: impl IntoElement, menu: Option<impl IntoElement>) -> Div {
    div().relative().child(button).children(menu)
}

pub fn floating(
    place: Place,
    element: impl IntoElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let anchor = match place {
        Place::Below => Anchor::TopLeft,
        Place::BelowRight => Anchor::TopRight,
        Place::Above => Anchor::BottomLeft,
        Place::AboveRight => Anchor::BottomRight,
    };
    let body = div()
        .when_else(matches!(place, Place::Below | Place::BelowRight), |el| el.pt(px(4.)), |el| el.pb(px(4.)))
        .child(element);
    let at = div().absolute();
    let at = match place {
        Place::Below => at.left_0().bottom_0(),
        Place::BelowRight => at.right_0().bottom_0(),
        Place::Above => at.left_0().top_0(),
        Place::AboveRight => at.right_0().top_0(),
    };
    at.child(layer(anchored().anchor(anchor), body, on_close))
}

/// Shows an element at a point of the window, for example the menu of a right click.
pub fn floating_at(
    point: Point<Pixels>,
    element: impl IntoElement,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    div().absolute().child(layer(anchored().position(point), div().child(element), on_close))
}

fn layer(at: Anchored, body: Div, on_close: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    let close = Rc::new(on_close);
    let (left, right) = (close.clone(), close);
    let shield = anchored().position(Point::default()).child(
        div()
            .occlude()
            .size(px(8192.))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                left(window, cx);
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                right(window, cx);
                cx.stop_propagation();
            }),
    );
    let body = body.occlude().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    div()
        .child(deferred(shield).with_priority(2))
        .child(deferred(at.snap_to_window_with_margin(px(8.)).child(body)).with_priority(3))
}

struct Tip {
    text: SharedString,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui_kit::Context<Self>) -> impl IntoElement {
        div().pt(px(6.)).pl(px(6.)).child(
            div()
                .type_body()
                .type_small()
                .px(px(8.))
                .py(px(4.))
                .max_w(px(320.))
                .rounded(px(size::RADIUS))
                .bg(cx.colors().inverse)
                .text_color(cx.colors().on_inverse)
                .child(self.text.clone()),
        )
    }
}

/// The text that shows when the pointer stays on an element.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip { text: text.clone() }).into()
}

struct Item {
    icon: Option<Icon>,
    lead: Option<AnyElement>,
    label: SharedString,
    detail: Option<SharedString>,
    key: Option<SharedString>,
    checked: bool,
    is_apart: bool,
    is_disabled: bool,
    on_click: OnClick,
}

/// A list of actions or of choices.
#[derive(IntoElement)]
pub struct Menu {
    id: SharedString,
    width: f32,
    title: Option<SharedString>,
    items: Vec<Item>,
    footer: Option<AnyElement>,
    keyboard: Option<FocusHandle>,
}

impl Menu {
    pub fn new(id: impl Into<SharedString>) -> Self {
        Self { id: id.into(), width: 220., title: None, items: Vec::new(), footer: None, keyboard: None }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn item(
        mut self,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(Item {
            icon: None,
            lead: None,
            label: label.into(),
            detail: None,
            key: None,
            checked: false,
            is_apart: false,
            is_disabled: false,
            on_click: Rc::new(on_click),
        });
        self
    }

    fn last(mut self, change: impl FnOnce(&mut Item)) -> Self {
        if let Some(item) = self.items.last_mut() {
            change(item);
        }
        self
    }

    /// The icon of the last item.
    pub fn icon(self, icon: Icon) -> Self {
        self.last(|item| item.icon = Some(icon))
    }

    /// An element before the label of the last item, in place of its icon.
    pub fn lead(self, lead: impl IntoElement) -> Self {
        self.last(|item| item.lead = Some(lead.into_any_element()))
    }

    pub fn detail(self, detail: impl Into<SharedString>) -> Self {
        self.last(|item| item.detail = Some(detail.into()))
    }

    pub fn key(self, key: impl Into<SharedString>) -> Self {
        self.last(|item| item.key = Some(key.into()))
    }

    pub fn checked(self, checked: bool) -> Self {
        self.last(|item| item.checked = checked)
    }

    /// The last item shows and does nothing. Its detail says why.
    pub fn disabled(self, disabled: bool) -> Self {
        self.last(|item| item.is_disabled = disabled)
    }

    /// The last item starts a group.
    pub fn apart(self) -> Self {
        self.last(|item| item.is_apart = true)
    }

    /// The arrows move between the items. The owner gives the keyboard to `focus` when the menu opens.
    pub fn keyboard(mut self, focus: &FocusHandle) -> Self {
        self.keyboard = Some(focus.clone());
        self
    }

    /// One handle for each item. The first one gets the keyboard if a key opened the menu.
    fn handles(&self, focus: &FocusHandle, window: &mut Window, cx: &mut App) -> Vec<FocusHandle> {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| Vec::new());
        let count = self.items.len();
        let is_new = state.read(cx).is_empty();
        let handles = state.update(cx, |handles, cx| {
            handles.resize_with(count, || cx.focus_handle());
            handles.clone()
        });
        if is_new && window.last_input_was_keyboard() && focus.is_focused(window) {
            let first = handles.first().cloned();
            window.defer(cx, move |window, cx| {
                if let Some(first) = first {
                    first.focus(window, cx);
                }
            });
        }
        handles
    }

    pub fn footer(mut self, element: impl IntoElement) -> Self {
        self.footer = Some(element.into_any_element());
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let has_check = self.items.iter().any(|item| item.checked);
        let handles = self.keyboard.as_ref().map(|focus| self.handles(focus, window, cx)).unwrap_or_default();
        div()
            .id(self.id.clone())
            .when_some(self.keyboard, |el, focus| {
                let handles = handles.clone();
                el.track_focus(&focus).on_key_down(move |event, window, cx| move_in(&handles, event, window, cx))
            })
            .floating(cx)
            .type_body()
            .text_color(c.text)
            .col()
            .w(px(self.width))
            .p(px(4.))
            .role(gpui_kit::accesskit::Role::Menu)
            .children(
                self.title.map(|title| {
                    div().type_small().text_color(c.text_faint).px(px(8.)).pt(px(4.)).pb(px(2.)).child(title)
                }),
            )
            .children(self.items.into_iter().enumerate().map(|(index, item)| {
                let off = item.is_disabled;
                let row = div()
                    .id(ElementId::NamedInteger(self.id.clone(), index as u64))
                    .test_support()
                    .when_some(handles.get(index), |el, focus| el.track_focus(focus))
                    .role(gpui_kit::accesskit::Role::MenuItem)
                    .aria_label(item.label.clone())
                    .tab_index(0)
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(size::RADIUS))
                    .when_else(
                        off,
                        |el| el.text_color(c.text_faint),
                        |el| el.cursor_pointer().hover(move |s| s.bg(c.hover)),
                    )
                    .focus_visible(move |s| s.bg(c.hover))
                    .children(item.lead)
                    .children(item.icon.map(|i| icon(i).mt(px(2.)).text_color(c.text_faint)))
                    .child(
                        div()
                            .col()
                            .fill()
                            .child(div().truncate().child(item.label))
                            .children(item.detail.map(|d| div().type_small().text_color(c.text_faint).child(d))),
                    )
                    .children(item.key.map(|key| div().pt(px(2.)).child(key_hint(key, cx))))
                    .when(has_check, |el| {
                        el.child(
                            div().size(px(size::ICON)).mt(px(2.)).when(item.checked, |el| el.child(icon(Icon::Check))),
                        )
                    })
                    .when(!off, |el| el.on_click(move |event, window, cx| (item.on_click)(event, window, cx)));
                div().when(item.is_apart, |el| el.mt(px(4.)).pt(px(4.)).border_t_1().border_color(c.line)).child(row)
            }))
            .children(self.footer.map(|f| div().mt(px(4.)).pt(px(4.)).border_t_1().border_color(c.line).child(f)))
    }
}

fn move_in(items: &[FocusHandle], event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let Some(last) = items.len().checked_sub(1) else { return };
    let at = items.iter().position(|item| item.is_focused(window));
    let next = match event.keystroke.key.as_str() {
        "down" => at.map_or(0, |at| if at == last { 0 } else { at + 1 }),
        "up" => at.map_or(last, |at| at.checked_sub(1).unwrap_or(last)),
        "home" => 0,
        "end" => last,
        _ => return,
    };
    items[next].focus(window, cx);
    window.prevent_default();
    cx.stop_propagation();
}
