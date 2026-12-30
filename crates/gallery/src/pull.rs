//! The files of a pull request on its first page: read, with comments, and at the root of the repository. The icons of
//! all the kinds of files, then those of the files that Git ignores. The comments to pick, and the checks in a thread.

use ui::prelude::*;

pub fn files() -> impl IntoElement {
    plain_rows([
        FileLine::new("file-read", "crates/editor/src/buffer.rs", 188, 41)
            .read(true)
            .comments(1)
            .on_click(|_, _, _| {}),
        FileLine::new("file-new", "crates/editor/src/parts.rs", 71, 0).on_click(|_, _, _| {}),
        FileLine::new("file-root", "CHANGELOG.md", 3, 0).comments(2).on_click(|_, _, _| {}),
    ])
}

pub fn file_icons() -> impl IntoElement {
    let ignored = ["node_modules", ".env", "debug.log"].map(|name| match name {
        "node_modules" => FileIcon::folder(name, false),
        _ => FileIcon::of(name),
    });
    let all = FileIcon::ALL.iter().map(|glyph| file_icon(*glyph, false));
    div().row().flex_wrap().gap(px(14.)).children(all).children(ignored.map(|glyph| file_icon(glyph, true)))
}

pub fn check_rows(cx: &App) -> impl IntoElement {
    let rows = [
        CheckRow::new("check-on", "The node still reads this key", true)
            .mark(Dot::new(Tone::Signal))
            .name("issue (blocking)")
            .end("store.py:94")
            .on_toggle(|_, _, _| {}),
        CheckRow::new("check-off", "The excerpt stops at 280 characters", false)
            .mark(Dot::new(Tone::Faint))
            .name("question")
            .end("query.py:61")
            .on_toggle(|_, _, _| {}),
        CheckRow::new("check-gone", "No test for a page without a title", false)
            .mark(Dot::new(Tone::Faint))
            .name("nitpick")
            .end("Line gone from the PR"),
    ];
    card_rows(rows, cx)
}

/// The checks of a pull request in a thread, one line for each state.
pub fn checks(cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let rows = [
        StatusLine::new("check-failed", icon(Icon::Close).text_color(c.removed), "integration / postgres")
            .detail("FAILED tests/test_split.py::test_whole_page - AssertionError: 3 != 4")
            .state("Failed", Tone::Bad)
            .failed(true),
        StatusLine::new("check-running", Waves::new(), "image").state("Running", Tone::Faint),
        StatusLine::new("check-passed", icon(Icon::Check).text_color(c.added), "lint")
            .detail("Ruff and mypy pass")
            .state("Passed", Tone::Good),
        StatusLine::new("check-skipped", icon(Icon::StepOver).text_color(c.text_faint), "deploy")
            .detail("Waits for the tests")
            .state("Skipped", Tone::Faint),
    ];
    StepCard::new("checks", Icon::Pull, Tone::Bad, "PR #42")
        .detail("fix(pages): keep the whole text of a page")
        .end(Button::new("checks-open", "Open PR").small().quiet().after(Icon::External))
        .rows(rows)
        .actions([
            Button::new("checks-fix", "Fix with Claude").small().primary().into_any_element(),
            Button::new("checks-log", "View log").small().after(Icon::External).into_any_element(),
        ])
        .note("Watched until merged")
}
