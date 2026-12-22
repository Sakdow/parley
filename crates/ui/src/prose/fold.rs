//! The blocks that `source` writes: the facts at the top of a page, its margins, and the parts that fold.

use super::{markdown, source};
use crate::{Icon, Layout as _, Tokens as _, Type as _, parts::icon, size};
use gpui_kit::{
    AnyElement, App, SharedString, TestSupportExt as _, Window,
    accesskit::Role,
    component::text::{MarkdownExtensions, MarkdownNode, markdown_ast::Node},
    div,
    prelude::*,
    px,
};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

/// The room above and under the text of a page.
const ABOVE: f32 = 20.;
const UNDER: f32 = 64.;

struct Fold {
    is_open: bool,
    title: SharedString,
    body: SharedString,
    key: u64,
}

type Facts = Vec<(SharedString, SharedString)>;

pub fn install(blocks: MarkdownExtensions) -> MarkdownExtensions {
    blocks
        .block_parser(|node, _| read(node))
        .block_renderer(source::HEAD, |node, _, cx| match node.data::<Facts>() {
            Some(facts) => head(facts, cx),
            None => div().into_any_element(),
        })
        .block_renderer(source::FOOT, |_, _, _| div().h(px(UNDER)))
        .block_renderer(source::FOLD, |node, window, cx| match node.data::<Fold>() {
            Some(fold) => draw(fold, window, cx),
            None => div().into_any_element(),
        })
}

fn read(node: &Node) -> Option<MarkdownNode> {
    let Node::Code(code) = node else { return None };
    match code.lang.as_deref()? {
        source::HEAD => {
            let facts = code.value.lines().filter_map(|line| line.split_once('\t'));
            let facts: Facts = facts.map(|(name, value)| (name.to_string().into(), value.to_string().into())).collect();
            Some(MarkdownNode::new(source::HEAD, facts))
        }
        source::FOOT => Some(MarkdownNode::new(source::FOOT, ())),
        name @ (source::FOLD | source::OPEN_FOLD) => {
            let (title, body) = code.value.split_once('\n').unwrap_or((&code.value, ""));
            let mut hasher = DefaultHasher::new();
            code.value.hash(&mut hasher);
            let (title, body): (SharedString, SharedString) = (title.to_string().into(), body.to_string().into());
            let text = format!("{title}\n{body}");
            let is_open = name == source::OPEN_FOLD;
            let fold = Fold { is_open, title, body, key: hasher.finish() };
            Some(MarkdownNode::new(source::FOLD, fold).text(text))
        }
        _ => None,
    }
}

fn head(facts: &Facts, cx: &App) -> AnyElement {
    let c = cx.colors();
    let facts = facts.iter().map(|(name, value)| {
        div()
            .row()
            .max_w_full()
            .gap(px(6.))
            .child(div().flex_none().text_color(c.text_faint).child(name.clone()))
            .child(div().min_w_0().truncate().text_color(c.text_soft).child(value.clone()))
    });
    let mut facts = facts.peekable();
    let has_facts = facts.peek().is_some();
    div()
        .pt(px(ABOVE))
        .when(has_facts, |el| {
            el.pb(px(8.)).child(div().flex().flex_wrap().gap_x(px(16.)).gap_y(px(2.)).type_small().children(facts))
        })
        .into_any_element()
}

fn draw(fold: &Fold, window: &mut Window, cx: &mut App) -> AnyElement {
    let first = fold.is_open;
    let state = window.use_keyed_state(("fold", fold.key), cx, move |_, _| first);
    let is_open = *state.read(cx);
    let c = *cx.colors();
    let mark = if is_open { Icon::ChevronDown } else { Icon::ChevronRight };
    let title = div()
        .id(("fold-title", fold.key))
        .test_support()
        .role(Role::Button)
        .aria_label(fold.title.clone())
        .aria_expanded(is_open)
        .tab_index(0)
        .row()
        .gap(px(8.))
        .min_h(px(30.))
        .ml(px(-8.))
        .px(px(8.))
        .rounded(px(size::RADIUS))
        .cursor_pointer()
        .text_color(c.text)
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.bg(c.hover))
        .child(icon(mark).size(px(size::ICON_SMALL)).text_color(c.text_faint))
        .child(div().fill().strong().child(fold.title.clone()))
        .on_click(move |_, _, cx| {
            state.update(cx, |is_open, cx| {
                *is_open = !*is_open;
                cx.notify();
            });
        });
    let body = is_open.then(|| {
        div().pl(px(size::ICON_SMALL + 8.)).pt(px(4.)).child(markdown(("fold-body", fold.key), fold.body.clone(), cx))
    });
    div().col().child(title).children(body).into_any_element()
}
