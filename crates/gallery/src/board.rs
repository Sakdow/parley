//! The pages of lists and what leads to them: the sidebar, the path in the top bar, the rows of work, and the line that
//! says what the user just did.

use ui::prelude::*;

/// The pages of the app with their counts, then the conversations.
pub fn sidebar(cx: &App) -> impl IntoElement {
    let count = |count: usize, tone: SideTone| side_count(count, tone, cx);
    let pages = [
        NavRow::new("nav-new", Icon::Plus, "New thread").framed().end(key_hint("Ctrl N", cx)),
        NavRow::new("nav-find", Icon::Search, "Search").outlined().end(key_hint("Ctrl K", cx)),
        NavRow::new("nav-work", Icon::Rows, "Work").selected(true).end(count(6, SideTone::Asks)),
        NavRow::new("nav-tickets", Icon::Ticket, "Tickets").end(count(4, SideTone::Plain)),
        NavRow::new("nav-reviews", Icon::Pull, "Reviews").end(count(3, SideTone::Asks)),
        NavRow::new("nav-agents", Icon::Agents, "Agents").end(count(2, SideTone::Works)),
        NavRow::new("nav-code", Icon::Folder, "Code").end(key_hint("Ctrl E", cx)),
    ];
    let threads = [
        SideRow::new("side-asks", "Retry the webhooks once")
            .mark(SideMark::Asks)
            .detail("Question")
            .on_menu(|_, _, _| {}),
        SideRow::new("side-works", "Split the long pages").mark(SideMark::Works).detail("Writing").selected(true),
        SideRow::new("side-failed", "Upgrade the parser").mark(SideMark::Failed).detail("Turn failed"),
        SideRow::new("side-paused", "Load test of the queue").mark(SideMark::Paused).age("2h"),
        SideRow::new("side-kept", "Keep the whole text of a page").mark(SideMark::Kind(Icon::Pull)).age("1d"),
        SideRow::new("side-quiet", "Why the cache grows").age("5w"),
    ];
    let foot = [
        NavRow::new("nav-errors", Icon::Bug, "App errors").narrow().end(count(1, SideTone::Plain)),
        NavRow::new("nav-setup", Icon::Goal, "Setup").narrow(),
    ];
    let settings = Button::icon("nav-settings", Icon::Settings, "Settings");
    div()
        .col()
        .w(px(size::SIDEBAR + 8.))
        .bg(cx.colors().window)
        .child(div().col().p(px(8.)).gap(px(2.)).children(pages))
        .child(side_title("Your turn", cx))
        .child(div().col().px(px(8.)).children(threads))
        .child(div().px(px(8.)).pb(px(8.)).child(side_more("side-more", "3 older threads", |_, _, _| {}, cx)))
        .child(side_foot(foot, settings, true, cx))
}

/// A page alone, a page of a workspace, and a page under another one.
pub fn paths() -> impl IntoElement {
    div().col().gap(px(10.)).child(Crumbs::new("Work")).child(Crumbs::new("Code").place(Some("Orbit".into()))).child(
        Crumbs::new("Retry the webhooks once").place(Some("Orbit".into())).link(
            "crumb-tickets",
            "Tickets",
            |_, _, _| {},
        ),
    )
}

pub fn marks() -> impl IntoElement {
    let marks = |size: f32| {
        div()
            .row()
            .gap(px(12.))
            .child(WorkMark::ticket(Icon::Bug, "nodes").size(size))
            .child(WorkMark::ticket(Icon::Flag, "pages").size(size))
            .child(WorkMark::review("camille").size(size))
            .child(WorkMark::thread().size(size))
    };
    div().col().gap(px(10.)).child(marks(28.)).child(marks(20.))
}

/// A page of lists: its head, a group that waits for the user, then a group where Claude works.
pub fn work(cx: &App) -> impl IntoElement {
    let kinds = Segmented::new("gallery-kind", 0)
        .option("All")
        .icon(Icon::Rows)
        .counted("Tickets", 4)
        .icon(Icon::Ticket)
        .counted("Reviews", 3)
        .icon(Icon::Pull);
    let ask = AskField::new("gallery-ask", Icon::Plus, "Ask, or paste a ticket").key("Ctrl N");
    div()
        .col()
        .child(board_head("Work", [kinds]).child(ask))
        .child(board_title("Your turn", Some(2), cx))
        .child(
            WorkRow::new("work-question", WorkMark::ticket(Icon::Bug, "nodes"), "Retry the webhooks once")
                .place("SHOP-12, nodes")
                .question("Which delay between two tries?")
                .age("4m")
                .child(Button::new("work-answer", "Answer")),
        )
        .child(
            WorkRow::new("work-review", WorkMark::review("camille"), "Keep the whole text of a page")
                .place("PR #42, pages")
                .question("2 comments to read")
                .third(change_size("14 files", 954, 260, cx))
                .age("1h")
                .selected(true)
                .child(Button::new("work-read", "Read")),
        )
        .child(board_title("Claude working", Some(1), cx))
        .child(
            WorkRow::new("work-live", WorkMark::thread(), "Split the long pages")
                .says("Runs the tests")
                .works(true)
                .age("Now"),
        )
        .child(
            WorkRow::new("work-idle", WorkMark::review("robin"), "Upgrade the parser")
                .says("Waits for its author")
                .third(change_size("3 files", 63, 2, cx))
                .age("2d"),
        )
}

/// What the user just did, with and without the way to take it back.
pub fn lines() -> impl IntoElement {
    div()
        .col()
        .items_start()
        .gap(px(10.))
        .child(
            ToastLine::new("toast-undo", "Worktree removed. The branch stays.")
                .child(Button::new("toast-undo-act", "Undo").quiet().small()),
        )
        .child(ToastLine::new("toast-plain", "Path copied"))
}
