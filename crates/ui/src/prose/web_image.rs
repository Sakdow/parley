//! An image of the web, as its text and a link. Nothing loads from the network while the user reads.

use super::{
    link::{self, Link},
    place,
};
use crate::{Icon, Layout as _, Tokens as _, parts::icon, size};
use gpui_kit::{
    App, ElementId, SharedString, Window,
    accesskit::Role,
    component::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin, markdown_ast::Node},
    div,
    prelude::*,
    px,
};

pub struct WebImage;

struct Shown {
    text: SharedString,
    url: SharedString,
}

fn is_web(url: &str) -> bool {
    link::read(url) == Some(Link::Web)
}

impl MarkdownPlugin for WebImage {
    fn name(&self) -> &str {
        "web-image"
    }

    fn parse(&self, node: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        // A badge is an image in a link. The link is the useful part.
        let (image, target) = match node {
            Node::Image(image) => (image, &image.url),
            Node::Link(link) => match link.children.as_slice() {
                [Node::Image(image)] => (image, &link.url),
                _ => return None,
            },
            _ => return None,
        };
        if !is_web(&image.url) {
            return None;
        }
        let text = if image.alt.is_empty() { "Image" } else { &image.alt };
        let shown = Shown { text: text.to_string().into(), url: target.clone().into() };
        Some(MarkdownNode::new(self.name(), shown).text(text.to_string()))
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(shown) = node.data::<Shown>() else { return div().into_any_element() };
        let c = *cx.colors();
        let (url, place) = (shown.url.clone(), place::here(cx));
        let at = node.source_range().map_or(0, |range| range.start);
        div()
            .id(ElementId::from(("web-image", at)))
            .role(Role::Link)
            .aria_label(shown.text.clone())
            .row()
            .gap(px(4.))
            .pr(px(8.))
            .cursor_pointer()
            .text_color(c.link)
            .hover(|s| s.underline())
            .child(icon(Icon::External).size(px(size::ICON_SMALL)))
            .child(shown.text.clone())
            .on_click(move |_, window, cx| place::follow(place.as_ref(), &url, window, cx))
            .into_any_element()
    }
}
