//! Where the user is, in the top bar: the workspace, the page and the thing that is open.

use super::OnClick;
use crate::{Layout as _, Tokens as _, Type as _};
use gpui_kit::{App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px, relative};
use std::rc::Rc;

/// A path of plain text. The pages above the current one are links, and the last part is the title of the page.
#[derive(IntoElement, Default)]
pub struct Crumbs {
    place: Option<SharedString>,
    links: Vec<(ElementId, SharedString, OnClick)>,
    here: SharedString,
}

impl Crumbs {
    /// `here` is the title of the open page.
    pub fn new(here: impl Into<SharedString>) -> Self {
        Self { here: here.into(), ..Self::default() }
    }

    /// The workspace of the window.
    pub fn place(mut self, name: Option<SharedString>) -> Self {
        self.place = name;
        self
    }

    /// A page above the open one.
    pub fn link(
        mut self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.links.push((id.into(), name.into(), Rc::new(action)));
        self
    }
}

impl RenderOnce for Crumbs {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let slash = move || div().flex_none().text_color(c.text_faint).child("/");
        let has_place = self.place.is_some();
        let place = self.place.map(|name| {
            div().id("workspace-crumb").test_support().aria_label(name.clone()).min_w(px(40.)).truncate().child(name)
        });
        let links = self.links.into_iter().enumerate().map(move |(index, (id, name, action))| {
            let link = div()
                .id(id)
                .test_support()
                .role(gpui_kit::accesskit::Role::Link)
                .aria_label(name.clone())
                .tab_index(0)
                .cursor_pointer()
                .hover(move |s| s.text_color(c.text_strong).underline())
                .focus_visible(move |s| s.text_color(c.link))
                .child(name)
                .on_click(move |event, window, cx| action(event, window, cx));
            div().row().flex_none().gap(px(8.)).when(has_place || index > 0, |el| el.child(slash())).child(link)
        });
        let links: Vec<_> = links.collect();
        let then = has_place || !links.is_empty();
        div()
            .row()
            .min_w_0()
            .flex_shrink_1()
            .max_w(relative(0.75))
            .gap(px(8.))
            .text_color(c.text_soft)
            .children(place)
            .children(links)
            .when(!self.here.is_empty(), |el| {
                el.when(then, |el| el.child(slash())).child(
                    div()
                        .id("title")
                        .test_support()
                        .role(gpui_kit::accesskit::Role::Heading)
                        .aria_label(self.here.clone())
                        .min_w_0()
                        .strong()
                        .truncate()
                        .text_color(c.text_strong)
                        .child(self.here),
                )
            })
    }
}
