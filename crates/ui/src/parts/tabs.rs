use super::{OnClick, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px,
};
use std::rc::Rc;

pub struct Tab {
    icon: Icon,
    label: SharedString,
    count: Option<usize>,
    on_click: OnClick,
    on_close: Option<OnClick>,
}

impl Tab {
    pub fn new(
        icon: Icon,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { icon, label: label.into(), count: None, on_click: Rc::new(on_click), on_close: None }
    }

    /// A cross that closes the tab. It shows on the open tab, and on the others under the pointer.
    pub fn on_close(mut self, on_close: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }

    pub fn count(mut self, count: usize) -> Self {
        self.count = (count > 0).then_some(count);
        self
    }
}

/// The tabs of the right panel, with the actions of the open tab at the end.
#[derive(IntoElement)]
pub struct Tabs {
    id: SharedString,
    tabs: Vec<Tab>,
    selected: usize,
    after: Option<AnyElement>,
    actions: Vec<AnyElement>,
}

impl Tabs {
    pub fn new(id: impl Into<SharedString>, selected: usize) -> Self {
        Self { id: id.into(), tabs: Vec::new(), selected, after: None, actions: Vec::new() }
    }

    pub fn tab(mut self, tab: Tab) -> Self {
        self.tabs.push(tab);
        self
    }

    /// An element just after the last tab.
    pub fn after(mut self, element: impl IntoElement) -> Self {
        self.after = Some(element.into_any_element());
        self
    }
}

impl ParentElement for Tabs {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for Tabs {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .row()
            .flex_none()
            .h(px(size::TAB_BAR))
            .pl(px(4.))
            .pr(px(8.))
            .gap(px(2.))
            .border_b_1()
            .border_color(c.line)
            .children(self.tabs.into_iter().enumerate().map(|(index, tab)| {
                let on = index == self.selected;
                let group: SharedString = format!("{}-{index}", self.id).into();
                let close = tab.on_close.map(|on_close| {
                    div()
                        .id(ElementId::NamedInteger(format!("{}-close", self.id).into(), index as u64))
                        .test_support()
                        .role(gpui_kit::accesskit::Role::Button)
                        .aria_label(format!("Fermer l’onglet {}", tab.label))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(18.))
                        .mr(px(-6.))
                        .rounded(px(4.))
                        .text_color(c.text_faint)
                        .cursor_pointer()
                        .when(!on, |el| el.invisible().group_hover(group.clone(), |s| s.visible()))
                        .hover(move |s| s.bg(c.hover).text_color(c.text))
                        .child(icon(Icon::Close).size(px(12.)))
                        .on_click(move |event, window, cx| {
                            cx.stop_propagation();
                            on_close(event, window, cx);
                        })
                });
                div()
                    .group(group.clone())
                    .id(ElementId::NamedInteger(self.id.clone(), index as u64))
                    .test_support()
                    .role(gpui_kit::accesskit::Role::Tab)
                    .aria_label(tab.label.clone())
                    .aria_selected(on)
                    .tab_index(0)
                    .relative()
                    .row()
                    .flex_none()
                    .gap(px(6.))
                    .h_full()
                    .px(px(12.))
                    .text_color(if on { c.text } else { c.text_faint })
                    .cursor_pointer()
                    .hover(move |s| s.text_color(c.text))
                    .focus_visible(move |s| s.text_color(c.link))
                    .child(icon(tab.icon).size(px(15.)))
                    .child(tab.label)
                    .children(tab.count.map(|n| div().type_small().text_color(c.text_faint).child(n.to_string())))
                    .children(close)
                    .when(on, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left(px(12.))
                                .right(px(12.))
                                .bottom(px(-1.))
                                .h(px(2.))
                                .rounded_full()
                                .bg(c.text),
                        )
                    })
                    .on_click(move |event, window, cx| (tab.on_click)(event, window, cx))
            }))
            .children(self.after)
            .child(div().fill())
            .child(div().row().flex_none().gap(px(6.)).children(self.actions))
    }
}
