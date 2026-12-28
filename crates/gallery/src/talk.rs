//! The threads of the sidebar, and the questions that Claude asked in a conversation.

use ui::prelude::*;

/// A thread that waits for the user, one at work with its agents, one at work alone, one that failed, then two
/// recent ones, the second with a draft. The hover of a row shows its menu button.
pub fn threads() -> Div {
    let row =
        |id: &'static str, title: &'static str| ThreadRow::new(id, title).on_click(|_, _, _| {}).on_menu(|_, _, _| {});
    let agents = ["Structure", "Why the looks were refused", "Critique as the user", "Craft", "Information"];
    div()
        .col()
        .gap(px(1.))
        .w(px(size::SIDEBAR))
        .child(row("t-waits", "Explore the look").mark(ThreadMark::Waits).detail("Ready to ship", true))
        .child(
            row("t-agents", "Redesign of the app")
                .mark(ThreadMark::Works)
                .faces(agents)
                .detail("5 agents", false)
                .end("4m")
                .selected(true),
        )
        .child(
            row("t-works", "Support bot, truncated pages")
                .mark(ThreadMark::Works)
                .detail("Reading 4 files", false)
                .end("12m"),
        )
        .child(row("t-failed", "The build fails on main").mark(ThreadMark::Failed).detail("Failed", true))
        .child(row("t-recent", "Diagrams in the Markdown files").end("6d"))
        .child(
            row("t-draft", "Cost of a stock option").detail("Draft: And for the stores?", false).end("PR #1014 · 7d"),
        )
}

/// Questions that Claude asked: one choice picked, many picked with words of the user, and one left without answer.
pub fn asked() -> Div {
    let one = AskedQuestion::new("q-one", "Which database do the tests use?")
        .choice("Postgres", "The same as in production")
        .choice("SQLite", "In memory, faster")
        .picked([0]);
    let many = AskedQuestion::new("q-many", "Which screens get the new sidebar?")
        .choice("Threads", "")
        .choice("Reviews", "")
        .choice("Settings", "")
        .picked([0, 1])
        .own("And the code panel, later");
    let none = AskedQuestion::new("q-none", "Keep the old names of the settings?").choice("Yes", "").choice("No", "");
    div().col().gap(px(18.)).max_w(px(560.)).child(one).child(many).child(none)
}
