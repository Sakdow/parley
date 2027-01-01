//! The parts of the pages Code, Settings, Setup and App errors.

use ui::prelude::*;

/// The tabs of the page Code, its open files, and the copies of a repository.
pub fn code(cx: &App) -> impl IntoElement {
    let hue = cx.colors().link;
    let tabs = [
        CodeTab::new("gallery-changes", "Changes", 3, false).into_any_element(),
        CodeTab::new("gallery-worktrees", "Worktrees", 0, false).into_any_element(),
        FileTab::new("gallery-file", "src/pages/split.ts", true).unsaved(true).into_any_element(),
        FileTab::new("gallery-other", "README.md", false).into_any_element(),
    ];
    let more = |id: &'static str| Button::icon(id, Icon::More, "More");
    let open = |_: &ClickEvent, _: &mut Window, _: &mut App| {};
    let copies = [
        CopyRow::new("copy-asks", "feat/split-pages")
            .used(WorkMark::ticket(Icon::Bug, "nodes"), "Split the long pages", open)
            .works(true)
            .change("4 files", 120, 14, open)
            .state("2 commits ahead", "310 MB")
            .end(more("copy-asks-more")),
        CopyRow::new("copy-idle", "fix/cache")
            .idle("Merged 2 days ago")
            .state("Nothing to lose", "290 MB")
            .end(more("copy-idle-more")),
    ];
    let changed = ChangedCopy::new("gallery-changed", hue, "feat/split-pages", ("4 files", 120, 14), open);
    let work = CopyWork::new("gallery-work", WorkMark::thread(), "Split the long pages", true, open);
    let slim = Segmented::new("gallery-slim", 1).slim().option("Uncommitted").option("All");
    let file = FilePick::new("gallery-file", "page.ts", "The changed files").path("search/page.ts");
    let name = FilePick::new("gallery-name", "splitPages", "The names of the file").code();
    div()
        .col()
        .gap(px(12.))
        .child(div().row().gap(px(4.)).children(tabs))
        .child(div().row().gap(px(16.)).child(file).child(name))
        .child(div().row().gap(px(16.)).child(CopyPick::new("gallery-pick", hue, "feat/split-pages")).child(slim))
        .child(div().col().child(copies_title("nodes", hue, cx)).children(copies))
        .child(div().w(px(420.)).child(changed).child(work))
}

pub fn settings(cx: &App) -> impl IntoElement {
    let on = Switch::new("gallery-switch", "A review is ready", true);
    let pick = Pick::new("gallery-model", "Opus", |menu| {
        menu.item("Opus", |_, _, _| {}).checked(true).item("Sonnet", |_, _, _| {})
    });
    let rows = [
        SettingRow::new("A review is ready", "Claude read the PR and its comments wait for you").control(on),
        SettingRow::new("Model", "For the new conversations").control(pick),
        SettingRow::new("Address", "").wrong(Some("The forge does not answer at this address")),
        SettingRow::new("Version", "").control(setting_value("0.42.0", cx)),
    ];
    let word = setting_chip("dev/archive", Button::icon("gallery-chip", Icon::Close, "Remove"), cx);
    let minutes = (0..60_u64).map(|at| (at > 8).then_some(400 + at * 7 % 90)).collect();
    div()
        .col()
        .max_w(px(660.))
        .child(settings_group("Tell me when", rows, cx))
        .child(div().pt(px(16.)).child(setting_words([word])))
        .child(div().pt(px(16.)).child(memory_chart(minutes, cx)))
        .child(div().pt(px(16.)).child(setting_meter(49., 55., "499 MB", cx)))
}

/// The choices that show what they give.
pub fn looks(cx: &App) -> impl IntoElement {
    let theme = |id: &'static str, name: &'static str, lit| ThemeCard::new(id, name, lit);
    let themes = theme_cards([
        theme("gallery-dark", "Dark", Lit::Dark).picked(true),
        theme("gallery-light", "Light", Lit::Light),
        theme("gallery-system", "System", Lit::System),
    ]);
    let comment = sample_comment("Camille", "split.py, line 42", "Can we skip it?", ["Leaves in 5 s".into()], cx);
    let zoom = Slider::new("gallery-zoom", "Zoom", 160, 100..=400).step(5).unit(" %");
    div()
        .col()
        .max_w(px(660.))
        .gap(px(16.))
        .child(themes)
        .child(sample("gallery-comment", "A comment that waits", [comment], cx))
        .child(zoom)
}

pub fn setup(cx: &App) -> impl IntoElement {
    let row = |id: &'static str, mark, name: &'static str, detail: &'static str| SetupRow::new(id, mark, name, detail);
    div()
        .col()
        .max_w(px(680.))
        .child(setup_status("One part is missing. The rest is ready.", cx))
        .child(row("gallery-needed", SetupMark::Needed, "Claude Code", "No conversation starts without it."))
        .child(
            row("gallery-asks", SetupMark::Asks, "TypeScript, nodes", "Code cannot show the errors without it.")
                .actions([Button::new("gallery-later", "Later").quiet(), Button::new("gallery-install", "Install")]),
        )
        .child(row("gallery-later-row", SetupMark::Later, "Gitea", "No review and no PR without it."))
        .child(row("gallery-ready", SetupMark::Ready, "Git", "2.51.0"))
}

pub fn faults(cx: &App) -> impl IntoElement {
    let rows = [
        FaultRow::new("gallery-fix", FaultMark::Asks, "The size of a turn is not known", "Claude has a fix", "16:12")
            .selected(true),
        FaultRow::new(
            "gallery-studied",
            FaultMark::Works,
            "The map stays empty",
            "Claude looks for the cause",
            "14:48",
        ),
        FaultRow::new("gallery-plain", FaultMark::None, "The forge did not answer", "Not from the app", "Sunday"),
    ];
    let list = div().w(px(360.)).flex_none().child(fault_group("Fixes to read", 1, cx)).children(rows);
    let place = page_link("gallery-place", "crates/git/src/diff.rs:40", cx).type_code();
    let call = |at, call: &'static str, place: &'static str, is_own: bool| {
        fault_call(at, call, Some(place.into()), is_own, is_own.then_some(|_: &_, _: &mut _, _: &mut _| {}), cx)
    };
    let title = "The size of a turn is not known";
    let open = div()
        .col()
        .fill()
        .child(fault_title(title, "6 times, last 16:12", "Claude has a fix", place, "The repo has no commit yet.", cx))
        .child(fault_part("Cause", cx).child(fault_work("Claude looks for the cause.")))
        .child(
            fault_part("Fix of Claude", cx)
                .child(fault_line("Compare with the empty tree.", Some(line_counts(14, 3, cx).into_any_element())))
                .child(fault_note("Sure. Nothing else can cause this error.", cx)),
        )
        .child(fault_part("Log", cx).child(fault_log(["effect.measure", "git.measure"], cx)))
        .child(fault_actions([
            Button::new("gallery-accept", "Accept the fix").primary(),
            Button::new("gallery-refuse", "Refuse"),
        ]))
        .child(
            fault_part("Calls", cx).child(call(0, "git::diff::size", "crates/git/src/diff.rs:40", true)).child(call(
                1,
                "std::thread::start",
                "library/std/src/thread.rs:12",
                false,
            )),
        )
        .child(fault_part("Details", cx).child(fault_fact("Part", "Engine", cx)));
    div().flex().gap(px(32.)).child(list).child(open)
}
