//! What the forge says about a pull request: its state, the people, the checks and the description.

use super::files::lines;
use crate::{client::Ask as _, words};
use gpui_kit::{TestSupportExt as _, accesskit::Role};
use protocol::{Check, CheckState, Checks, Pull, PullState, Reviewer, ReviewerState};
use ui::prelude::*;

/// The panel head shows the title, so the page starts with what is under it. What waits for the user comes
/// first. The comments have their own tab.
pub fn info(pull: &Pull, waits: Option<AnyElement>, cx: &App) -> AnyElement {
    let head = div().col().child(story(pull, cx)).child(marks(pull, cx));
    let waits = waits.map(|waits| div().mt(px(20.)).child(waits));
    let page = page_column().pt(px(20.)).pb(px(48.)).child(head).children(waits);
    div()
        .id("pull-info")
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .child(page.child(div().mt(px(32.)).child(body(pull, None::<Div>, cx))))
        .into_any_element()
}

/// The description and the discussion, with the facts on the right.
pub fn body(pull: &Pull, talks: Option<impl IntoElement>, cx: &App) -> Div {
    let text = div().col().gap(px(32.)).child(description(pull, cx)).children(talks);
    page_body(text, facts(pull, cx))
}

/// Who opened the pull request, and when it last moved.
pub fn story(pull: &Pull, cx: &App) -> Div {
    let (now, zone) = (cx.now(), cx.zone());
    let opened = format!("Ouverte par {} {}", pull.author, words::ago(now, pull.created_at, zone));
    let moved = match (pull.state, pull.closed_at) {
        (PullState::Merged, Some(at)) => match &pull.merged_by {
            Some(who) => format!("Fusionnée par {who} {}", words::ago(now, at, zone)),
            None => format!("Fusionnée {}", words::ago(now, at, zone)),
        },
        (PullState::Closed, Some(at)) => format!("Fermée {}", words::ago(now, at, zone)),
        _ => format!("Mise à jour {}", words::ago(now, pull.updated_at, zone)),
    };
    div().text_color(cx.colors().text_soft).child(format!("{opened}. {moved}."))
}

/// The state, the link to the forge and the conflict, under the title.
pub fn marks(pull: &Pull, cx: &App) -> Div {
    let c = *cx.colors();
    let (state, dot) = match pull.state {
        PullState::Open if pull.draft => ("Brouillon", Dot::new(Tone::Plain).hollow()),
        PullState::Open => ("Ouverte", Dot::new(Tone::Good)),
        PullState::Merged => ("Fusionnée", Dot::hue(c.hues.violet)),
        PullState::Closed => ("Fermée", Dot::new(Tone::Bad)),
    };
    let state = div()
        .id("pull-state")
        .test_support()
        .role(Role::Status)
        .aria_label(state)
        .row()
        .flex_none()
        .gap(px(7.))
        .child(dot)
        .child(state);
    let url = pull.url.clone();
    let open = page_link("pull-open", format!("#{} dans {}", pull.number, pull.slug), cx)
        .test_support()
        .aria_label("Ouvrir dans Gitea")
        .on_click(move |_, _, cx| cx.open_url(&url));
    let conflict = pull.conflict.then(|| {
        div()
            .row()
            .flex_none()
            .gap(px(6.))
            .text_color(c.removed)
            .child(icon(Icon::Warning).size(px(size::ICON_SMALL)))
            .child(format!("Conflit avec {}", pull.base.branch))
    });
    page_marks().child(state).child(open).children(conflict)
}

/// The facts that a reviewer needs first. The others show only when they have a value.
fn facts(pull: &Pull, cx: &App) -> Div {
    let c = *cx.colors();
    let faint = |text: &'static str| div().text_color(c.text_faint).child(text);
    let branch = format!("{} → {}", pull.head.branch, pull.base.branch);
    let branch = div().min_w_0().truncate().type_code().child(branch);
    let size =
        format!("{}, {}", words::count(pull.files as usize, "fichier"), words::count(pull.commits as usize, "commit"));
    let size = div().row().gap(px(8.)).child(div().truncate().child(size)).child(lines(pull.added, pull.removed, cx));
    let assignees = (!pull.assignees.is_empty()).then(|| fact("Assignée à", pull.assignees.join(", "), cx));
    let reviewers = fact_group("Relecteurs", cx).map(|group| match pull.reviewers.is_empty() {
        true => group.child(faint("Personne")),
        false => group.children(pull.reviewers.iter().enumerate().map(|(at, one)| reviewer(at, one, cx))),
    });
    let tags = (!pull.labels.is_empty()).then(|| {
        let tag = |name: &String| {
            div()
                .px(px(6.))
                .rounded(px(size::RADIUS))
                .border_1()
                .border_color(c.line_strong)
                .type_small()
                .text_color(c.text_soft)
                .child(name.clone())
        };
        fact_group("Étiquettes", cx).child(div().flex().flex_wrap().gap(px(6.)).children(pull.labels.iter().map(tag)))
    });
    div()
        .col()
        .gap(px(10.))
        .child(fact_line("Branche", branch, cx))
        .child(fact_line("Taille", size, cx))
        .children(assignees)
        .children(pull.milestone.clone().map(|milestone| fact("Jalon", milestone, cx)))
        .child(reviewers)
        .child(fact_group("CI", cx).child(checks(pull.checks.as_ref(), cx)))
        .children(tags)
}

/// The person, then the state of the review in a mark and a short word. The date goes to the tooltip.
fn reviewer(at: usize, reviewer: &Reviewer, cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let (mark, color, said) = match reviewer.state {
        ReviewerState::Approved => (Icon::Check, c.added, "a approuvé"),
        ReviewerState::ChangesRequested => (Icon::Close, c.removed, "demande des changements"),
        ReviewerState::Commented => (Icon::Message, c.text_faint, "a commenté"),
        ReviewerState::Asked => (Icon::Clock, c.text_faint, "doit relire"),
    };
    let said = match reviewer.old {
        true => format!("{said}, avant le dernier push"),
        false => said.to_string(),
    };
    let label = format!("{} {said}", reviewer.login);
    let when = reviewer.at.map(|at| words::ago(cx.now(), at, cx.zone()));
    let tooltip = match &when {
        Some(when) => format!("{label}, {when}"),
        None => label.clone(),
    };
    div()
        .id(("reviewer", at))
        .test_support()
        .aria_label(label)
        .tooltip(tip(tooltip))
        .row()
        .gap(px(8.))
        .h(px(size::TREE_ROW))
        .child(Avatar::new(reviewer.login.clone()))
        .child(div().fill().truncate().child(reviewer.login.clone()))
        .child(icon(mark).size(px(size::ICON_SMALL)).flex_none().text_color(color))
        .when(reviewer.old, |el| el.opacity(0.6))
}

fn checks(checks: Option<&Checks>, cx: &App) -> AnyElement {
    let faint = |text: &'static str| div().text_color(cx.colors().text_faint).child(text).into_any_element();
    let Some(checks) = checks else { return faint("Pas encore lue") };
    if checks.all.is_empty() {
        return faint("Rien ne tourne sur ce commit");
    }
    let mut all: Vec<_> = checks.all.iter().enumerate().collect();
    all.sort_by_key(|(_, check)| check.state);
    div().col().children(all.into_iter().map(|(at, check)| self::check(at, check, cx))).into_any_element()
}

/// The detail of the check goes to its tooltip: the column has no room for it.
fn check(at: usize, check: &Check, cx: &App) -> AnyElement {
    let c = *cx.colors();
    let (mark, color) = check_mark(check.state, cx);
    let url = check.url.clone();
    let detail = check.detail.clone();
    div()
        .id(("check", at))
        .test_support()
        .role(Role::Link)
        .aria_label(check.name.clone())
        .row()
        .gap(px(8.))
        .h(px(size::TREE_ROW))
        .mx(px(-6.))
        .px(px(6.))
        .rounded(px(size::RADIUS))
        .child(icon(mark).size(px(size::ICON_SMALL)).flex_none().text_color(color))
        .child(div().fill().truncate().child(check.name.clone()))
        .when(!detail.is_empty(), |el| el.tooltip(tip(detail)))
        .when(!url.is_empty(), |el| {
            el.cursor_pointer()
                .hover(move |s| s.bg(c.hover))
                .child(icon(Icon::External).size(px(12.)).flex_none().text_color(c.text_faint))
                .on_click(move |_, _, cx| cx.open_url(&url))
        })
        .into_any_element()
}

pub fn check_mark(state: CheckState, cx: &App) -> (Icon, Hsla) {
    let c = cx.colors();
    match state {
        CheckState::Failure => (Icon::Close, c.removed),
        CheckState::Pending => (Icon::Clock, c.text_faint),
        CheckState::Warning => (Icon::Warning, c.text_soft),
        CheckState::Success => (Icon::Check, c.added),
        CheckState::Skipped => (Icon::StepOver, c.text_faint),
    }
}

fn description(pull: &Pull, cx: &App) -> Div {
    let body = pull.body.trim();
    let text = match body.is_empty() {
        true => div().text_color(cx.colors().text_faint).child("Pas de description.").into_any_element(),
        false => {
            div().id("pull-body").test_support().child(markdown("pull-body", body.to_string(), cx)).into_any_element()
        }
    };
    div().col().child(page_section("Description", cx)).child(text)
}
