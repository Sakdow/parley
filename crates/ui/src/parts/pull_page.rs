//! The page of a pull request: its parts beside the conversation about it, and its files one at a time.

use super::{Waves, icon, whole_label};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    pixel::{Points, owl::Calm},
    size,
};
use gpui_kit::{
    AnyElement, App, Div, FocusHandle, SharedString, Stateful, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};

/// The conversation takes a part of the window between these two widths.
const TALK: (f32, f32, f32) = (320., 0.28, 420.);
const HEAD: f32 = 44.;
/// The height of the counts of lines in the head of a file.
const COUNTS: f32 = 22.;
const TREE: f32 = 256.;

/// The head and the tabs, then the body. The caller adds its keys.
pub fn subject_page(
    id: &'static str,
    name: impl Into<SharedString>,
    focus: &FocusHandle,
    heads: impl IntoIterator<Item = AnyElement>,
    body: impl IntoElement,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Main)
        .aria_label(name.into())
        .track_focus(focus)
        .col()
        .size_full()
        .children(heads)
        .child(div().flex_1().min_h_0().child(body))
}

/// A tab that scrolls as a whole.
pub fn tab_page(id: &'static str, content: impl IntoElement) -> AnyElement {
    div().id(id).test_support().size_full().overflow_y_scroll().child(content).into_any_element()
}

/// What the page shows of its two sides.
pub enum BesideTalk {
    /// The conversation is closed.
    Page(AnyElement),
    Both {
        talk: AnyElement,
        page: AnyElement,
    },
    /// The conversation has all the width.
    Talk(AnyElement),
}

pub fn beside_talk(parts: BesideTalk, window: &Window, cx: &App) -> Div {
    let (least, part, most) = TALK;
    let width = (f32::from(window.viewport_size().width) * part).clamp(least, most);
    let row = div().flex().size_full();
    match parts {
        BesideTalk::Page(page) => row.child(div().fill().h_full().child(page)),
        BesideTalk::Talk(talk) => row.child(div().fill().h_full().child(talk)),
        BesideTalk::Both { talk, page } => {
            let side = div().flex_none().w(px(width)).h_full().border_r_1().border_color(cx.colors().line);
            row.child(side.child(talk)).child(div().fill().h_full().child(page))
        }
    }
}

/// A conversation under its title. `past` is the way to what Claude did before it.
pub fn talk_side(
    actions: impl IntoIterator<Item = AnyElement>,
    past: Option<AnyElement>,
    talk: impl IntoElement,
    cx: &App,
) -> Div {
    let c = cx.colors();
    let head = div()
        .row()
        .flex_none()
        .h(px(HEAD))
        .gap(px(4.))
        .pl(px(18.))
        .pr(px(8.))
        .border_b_1()
        .border_color(c.line)
        .type_body()
        .child(div().fill().strong().text_color(c.text_strong).child("Conversation"))
        .children(actions);
    let past = past.map(|past| talk_line(div().flex().child(past)).flex_none().pt(px(14.)));
    div().col().size_full().child(head).children(past).child(div().flex_1().min_h_0().child(talk))
}

/// The way to the pull requests before and after this one, then the menu.
pub fn pull_ways(pager: Option<impl IntoElement>, more: impl IntoElement) -> Div {
    div().row().flex_none().ml(px(6.)).children(pager).child(more)
}

/// What a conversation without a message can do.
pub fn talk_silent(id: &'static str, text: &'static str, cx: &App) -> impl IntoElement + use<> {
    let faint = cx.colors().text_faint;
    let words = div().id(id).test_support().aria_label(text).type_row().text_color(faint).child(text);
    let owl = Points::<Calm>::new("calm", ());
    div().size_full().col().items_center().justify_center().gap(px(18.)).px(px(18.)).child(owl).child(words)
}

/// A line over the conversation, in the column of its messages.
fn talk_line(line: impl IntoElement) -> Div {
    let line = div().w_full().max_w(px(size::TALK)).min_w_0().child(line);
    div().flex().justify_center().px(px(18.)).child(line)
}

/// The page over its bar.
pub fn over_bar(page: impl IntoElement, bar: Option<impl IntoElement>) -> Div {
    div().relative().col().size_full().child(div().flex_1().min_h_0().child(page)).children(bar)
}

/// A drawing that goes on behind its bar.
pub fn behind_bar(page: impl IntoElement, bar: Option<impl IntoElement>) -> Div {
    let bar = bar.map(|bar| div().absolute().left_0().right_0().bottom_0().child(bar));
    div().relative().size_full().child(page).children(bar)
}

/// A quiet text at the bottom of a menu.
pub fn menu_note(text: impl Into<SharedString>, cx: &App) -> Div {
    div().px(px(8.)).py(px(4.)).type_small().text_color(cx.colors().text_faint).child(text.into())
}

/// The page is on its way.
pub fn loads(text: impl Into<SharedString>, cx: &App) -> Div {
    let waves = Waves::new().quiet(cx.colors().text_soft);
    div().row().gap(px(8.)).p(px(18.)).type_row().text_color(cx.colors().text_faint).child(waves).child(text.into())
}

/// The tree of the files beside the open one. The head of the file stays at the top.
pub fn files_page(tree: Option<impl IntoElement>, head: impl IntoElement, file: impl IntoElement, cx: &App) -> Div {
    let tree =
        tree.map(|tree| div().flex_none().w(px(TREE)).h_full().border_r_1().border_color(cx.colors().line).child(tree));
    let file = div().flex_1().min_h_0().child(file);
    div().flex().size_full().children(tree).child(div().col().fill().h_full().child(head).child(file))
}

/// The open file: its name, its lines and what the user can do with it.
pub struct FileHead {
    pub name: SharedString,
    pub folder: SharedString,
    pub added: u32,
    pub removed: u32,
}

impl FileHead {
    pub fn draw(self, start: impl IntoElement, actions: impl IntoIterator<Item = AnyElement>, cx: &App) -> Div {
        let c = cx.colors();
        let lines = |sign: &str, count: u32, hue| {
            (count > 0).then(|| div().flex_none().type_body().text_color(hue).child(format!("{sign}{count}")))
        };
        let name = div().ml(px(4.)).flex_shrink(1.).min_w(px(60.)).truncate().strong().text_color(c.text_strong);
        let name = name.child(self.name);
        let line = || div().row().flex_none().h(px(COUNTS)).gap(px(6.));
        let counts = line().children(lines("+", self.added, c.added)).children(lines("−", self.removed, c.removed));
        // Without the room for both, the counts go to a second line, which the height cuts.
        let counts = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .flex_grow(0.01)
            .flex_shrink(1.)
            .min_w_0()
            .h(px(COUNTS))
            .overflow_hidden()
            .child(line())
            .child(counts);
        div()
            .row()
            .flex_none()
            .h(px(HEAD))
            .gap(px(6.))
            .pl(px(14.))
            .pr(px(12.))
            .bg(c.pane)
            .border_b_1()
            .border_color(c.line)
            .child(start)
            .child(name)
            .child(whole_label(self.folder).ml(px(2.)).fill().text_color(c.text_faint))
            .child(counts)
            .children(actions)
    }
}

/// A line of text that leads somewhere, with its arrow.
pub fn way_line(mark: impl IntoElement, text: impl Into<SharedString>, cx: &App) -> Div {
    let c = *cx.colors();
    div()
        .row()
        .min_h(px(30.))
        .gap(px(10.))
        .rounded(px(size::RADIUS))
        .type_row()
        .text_color(c.text_soft)
        .cursor_pointer()
        .hover(move |s| s.text_color(c.text_strong))
        .child(mark)
        .child(text.into())
        .child(icon(Icon::ChevronRight).size(px(12.)))
}
