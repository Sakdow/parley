//! The head of the page of a pull request and of a ticket, with their tabs.

use ui::prelude::*;

pub fn pull(cx: &App) -> impl IntoElement {
    let head = SubjectHead::new(WorkMark::review("camille").size(30.), "Keep the whole text of a page")
        .fact(SubjectFact::new("fact-state", "Open").dot(Dot::new(Tone::Good)).on_click(|_, _, _| {}))
        .fact(SubjectFact::new("fact-place", "pages #42").icon(Icon::Pull).on_click(|_, _, _| {}))
        .fact(SubjectFact::new("fact-who", "camille opened it on 12 May").icon(Icon::People))
        .fact(SubjectFact::new("fact-branch", "feat/whole-text into main").icon(Icon::Branch).on_click(|_, _, _| {}))
        .child(SubjectChip::new("chip-talk", Icon::Message, "Conversation").detail(Some("1 answer")).lit(true))
        .child(Pager::new("gallery-pulls", "pull request", Some(1), 8))
        .child(Button::icon("gallery-more", Icon::More, "More"));
    let tabs = SubjectTabs::new("gallery-tabs", 1)
        .tab(SubjectTab::new(Icon::Pull, "Pull request").short("1 to answer"))
        .tab(SubjectTab::new(Icon::Eye, "Claude’s review").short("0 of 3 read").tint(Some(cx.colors().signal)))
        .tab(SubjectTab::new(Icon::File, "Files").short("14").lines(954, 260))
        .tab(SubjectTab::new(Icon::Diagram, "Map"))
        .on_pick(|_, _, _| {});
    div().col().child(head).child(tabs)
}

pub fn ticket(cx: &App) -> impl IntoElement {
    let head = SubjectHead::new(WorkMark::ticket(Icon::Bug, "nodes").size(32.), "Retry the webhooks once")
        .fact(SubjectFact::new("fact-status", "In progress").dot(Dot::hue(cx.colors().hues.blue)).menu())
        .fact(SubjectFact::new("fact-key", "SHOP-12").icon(Icon::Ticket).on_click(|_, _, _| {}));
    let tabs = SubjectTabs::new("gallery-steps", 0)
        .tab(SubjectTab::new(Icon::Plan, "Plan").short("Writes it").works(true))
        .tab(SubjectTab::new(Icon::Code, "Code").started(false))
        .child(Button::icon("gallery-step", Icon::Plus, "Add a step").small());
    div().col().child(head).child(tabs)
}
