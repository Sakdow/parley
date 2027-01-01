//! The commits of a pull request, with its branch in their margin.

use crate::{
    Layout as _, Tokens as _, Type as _,
    pixel::{BRANCH, Branch, BranchFacts, Points, spot},
};
use gpui_kit::{
    AnyElement, App, Div, SharedString, Stateful, TestSupportExt as _, accesskit::Role, base::ObservedElement, div,
    prelude::*, px,
};

/// The height of a commit, which the branch follows.
pub const COMMIT: f32 = 30.;
/// The name of the place where the branch joins the base.
pub const JOINED: &str = "branch-joined";

/// The part of the page that has the commits.
pub fn commit_part() -> ObservedElement<Stateful<Div>> {
    div().id("commits").test_support().col()
}

/// One commit: the first line of its message, who made it, and when.
pub fn commit_row(
    at: usize,
    title: impl Into<SharedString>,
    who: impl Into<SharedString>,
    when: impl Into<SharedString>,
    cx: &App,
) -> AnyElement {
    let c = cx.colors();
    let (title, who, when) = (title.into(), who.into(), when.into());
    div()
        .id(("commit", at))
        .test_support()
        .role(Role::ListItem)
        .aria_label(format!("{title}, {who}, {when}"))
        .row()
        .h(px(COMMIT))
        .gap(px(12.))
        .child(div().fill().truncate().type_row().text_color(c.text).child(title))
        .child(div().flex_none().max_w(px(160.)).truncate().type_small().text_color(c.text_soft).child(who))
        .child(div().flex_none().type_small().text_color(c.text_faint).child(when))
        .into_any_element()
}

/// The last row of a merged branch. Without its text, the commits are still on their way.
pub fn commit_base(text: Option<impl Into<SharedString>>, cx: &App) -> AnyElement {
    let text = text.map(Into::into).unwrap_or_default();
    div()
        .id("commit-base")
        .test_support()
        .role(Role::ListItem)
        .aria_label(text.clone())
        .row()
        .h(px(COMMIT))
        .child(div().fill().truncate().type_row().text_color(cx.colors().text_strong).child(text))
        .into_any_element()
}

/// The branch beside its commits, from the oldest one. `is_merged` moves only when it changes on the page.
pub fn commit_list(commits: usize, is_merged: bool, rows: Vec<AnyElement>) -> Div {
    let facts = BranchFacts { commits, row: COMMIT as usize, merged: is_merged };
    let joined = is_merged.then(|| {
        let place = div().absolute().left_0().top(px(COMMIT * commits as f32)).size(px(12.)).h(px(COMMIT));
        place.child(spot(JOINED))
    });
    let margin = div().relative().flex_none().w(px(BRANCH as f32));
    let margin = margin.child(Points::<Branch>::new("branch", facts)).children(joined);
    div().flex().w_full().gap(px(10.)).pt(px(10.)).child(margin).child(div().col().fill().children(rows))
}
