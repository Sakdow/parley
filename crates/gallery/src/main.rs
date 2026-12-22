//! Shows all the components of the design system. `--image <file>` draws the page without a window.

extern crate gpui_kit as gpui;

mod pull;
mod team;

use anyhow::Result;
use gpui_kit::component::input::{InputState, TextareaState};
use std::path::PathBuf;
use ui::{
    code::{self, LineKind},
    prelude::*,
};

const SOURCE: &str = "import { Client } from 'pg';\n\n// The whole text of each page.\nexport async function fetchPages(client: Client, ids: string[]): Promise<Map<string, string>> {\n  if (ids.length === 0) return new Map();\n}";

struct Gallery {
    look: Look,
    segment: usize,
    switch: bool,
    tab: usize,
    menu: bool,
    field: Entity<InputState>,
    area: Entity<TextareaState>,
    queued: Entity<TextareaState>,
}

impl Gallery {
    fn new(look: Look, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            look,
            segment: 0,
            switch: true,
            tab: 1,
            menu: true,
            field: cx.new(|cx| InputState::new(window, cx).placeholder("Go to file")),
            area: cx.new(|cx| TextareaState::new(window, cx).placeholder("Ask, / for a skill, @ for a file")),
            queued: cx.new(|cx| {
                TextareaState::new(window, cx).default_value("Do the same for Claude’s answers, in Markdown.")
            }),
        })
    }

    fn part(title: &'static str, content: impl IntoElement, cx: &App) -> Div {
        div()
            .col()
            .gap(px(12.))
            .py(px(18.))
            .border_b_1()
            .border_color(cx.colors().line)
            .child(div().type_small().text_color(cx.colors().text_faint).child(title))
            .child(content)
    }

    /// The parts of a thread, in the order where the user meets them: the card, the plan, the changes, what Claude
    /// does now, what waits, what a command printed.
    fn chat(&self, cx: &App) -> Div {
        let plan = [
            ("Make your messages selectable", PlanMark::Done),
            ("Copy button on your messages", PlanMark::Done),
            ("Test the copy in the test window", PlanMark::Doing),
            ("Copy button on Claude’s texts", PlanMark::Todo),
        ];
        let card = StepCard::new("step-card", Icon::Goal, Tone::Signal, "Proposed plan")
            .detail("Waiting for your OK")
            .body(markdown("plan-text", "1. Read the moved folder\n2. Propose the new path", cx))
            .actions([
                Button::new("plan-run", "Run in Auto").primary().small().key("Enter").into_any_element(),
                Button::new("plan-fix", "Edit plan").small().into_any_element(),
            ])
            .note("Type the changes in the message box.");
        let queued = div()
            .col()
            .gap(px(6.))
            .child(
                QueuedMessage::new("queued-edit", "Sends first, at the end of the turn", "")
                    .editor(text_area(&self.queued, "Queued message"))
                    .hint("Enter saves")
                    .actions([
                        Button::new("queued-remove", "Remove").small().quiet(),
                        Button::new("queued-now", "Send now").small(),
                        Button::new("queued-save", "Save").small().primary(),
                    ]),
            )
            .child(QueuedMessage::new("queued", "Then:", "Run clippy and all the tests.").actions([
                Button::icon("queued-edit-1", Icon::Edit, "Edit").small().quiet(),
                Button::icon("queued-now-1", Icon::ArrowUp, "Send now").small().quiet(),
                Button::icon("queued-remove-1", Icon::Close, "Remove from queue").small().quiet(),
            ]));
        let printed: String = (1..=12).map(|n| format!("    Checking crate-{n:02} v0.1.0\n")).collect();
        let printed = format!("{printed}error: could not compile `window` (lib) due to 2 previous errors");
        let output = OutputBlock::new("output", printed, 4).tail().whole(false, |_, _, _| {}).actions([
            Button::new("join-output", "Add to message").small().quiet().into_any_element(),
            CopyButton::new("copy-output", "", "Copy output").into_any_element(),
        ]);
        let tags = Self::line()
            .gap(px(8.))
            .child(Tag::new("App error").tone(Tone::Bad))
            .child(Tag::new("Moved folder"))
            .child(Tag::new("Fixed").tone(Tone::Good));
        let column = || div().col().fill();
        div()
            .flex()
            .gap(px(40.))
            .child(
                column()
                    .child(Self::part("Card in a thread", card, cx))
                    .child(Self::part("Plan", PlanList::new("plan", plan.map(|(text, mark)| (text.into(), mark))), cx))
                    .child(Self::part("Check rows", Self::checks_rows(cx), cx))
                    .child(Self::part("Work of a turn", Self::changes(), cx))
                    .child(Self::part("Files of a PR", pull::files(), cx))
                    .child(Self::part("Swarm", team::team(cx), cx))
                    .child(Self::part("PR checks", Self::checks(cx), cx))
                    .child(Self::part("Tags", tags, cx)),
            )
            .child(column().child(Self::part("Queued messages", queued, cx)).child(Self::part(
                "Failed command output",
                output,
                cx,
            )))
    }

    fn checks_rows(cx: &App) -> impl IntoElement {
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

    /// The hues tell people, repositories and changes apart. Each one comes with its word.
    fn hues(cx: &App) -> impl IntoElement {
        let c = *cx.colors();
        let person = |name: &'static str| div().row().gap(px(6.)).child(Avatar::new(name)).child(name);
        let people = div()
            .row()
            .gap(px(16.))
            .children(["sacha", "camille", "robin"].map(person))
            .child(div().row().gap(px(6.)).child(Avatar::claude()).child("Claude"));
        let repo = |name: &'static str| div().row().gap(px(6.)).child(RepoMark::new(name)).child(name);
        let repos = div().row().gap(px(16.)).children(["nodes", "pages", "stack"].map(repo));
        let change = |change: FileChange, name: &'static str| {
            div().row().gap(px(4.)).child(ChangeLetter::new(change)).child(name)
        };
        let changes = div()
            .row()
            .gap(px(16.))
            .type_code()
            .child(change(FileChange::Added, "split.py"))
            .child(change(FileChange::Modified, "store.py"))
            .child(change(FileChange::Deleted, "old.py"))
            .child(change(FileChange::Renamed, "query.py"));
        let state = |dot: Dot, name: &'static str| div().row().gap(px(7.)).child(dot).child(name);
        let states = div()
            .row()
            .gap(px(16.))
            .child(state(Dot::new(Tone::Good), "Open"))
            .child(state(Dot::hue(c.hues.violet), "Merged"))
            .child(state(Dot::new(Tone::Bad), "Closed"))
            .child(state(Dot::new(Tone::Plain).hollow(), "Draft"));
        let tabs = Segmented::new("comment-filters", 0)
            .counted("All", 11)
            .counted("Drafts", 2)
            .counted("Mine", 4)
            .counted("Others", 5);
        div().col().gap(px(14.)).child(people).child(repos).child(changes).child(states).child(div().row().child(tabs))
    }

    /// A band and an emblem that show pictures of the user.
    fn pictured() -> Sign {
        let picture = |name: &str, zoom, y| Framed {
            file: PathBuf::from(format!("{}/../demo/assets/{name}", env!("CARGO_MANIFEST_DIR"))),
            zoom,
            x: 0,
            y,
        };
        Sign {
            band_image: Some(picture("dunes.svg", 120, -6)),
            emblem_image: Some(picture("mark.svg", 100, 0)),
            ..Sign::of("Trips")
        }
    }

    /// The signs of workspaces: each drawing in its band, an open band, emblems and the choice of a hue.
    fn signs(cx: &App) -> impl IntoElement {
        let sign = |name: &'static str, drawing: Drawing| Sign { drawing, ..Sign::of(name) };
        let band = |index: usize, sign: Sign, open: bool| {
            div().w(px(size::SIDEBAR)).child(Band::new(("band", index), &sign).detail("3 repos").open(open))
        };
        let bands = div()
            .row()
            .flex_wrap()
            .gap(px(12.))
            .child(band(0, sign("Orbit", Drawing::Waves), false))
            .child(band(1, sign("Atlas", Drawing::Contours), true))
            .child(band(2, sign("Lab", Drawing::Dots), false))
            .child(band(3, sign("Docs", Drawing::None), false))
            .child(band(4, Self::pictured(), false));
        let names = ["Orbit", "Atlas", "Lab", "Infra", "Design", "Mobile", "Docs", "Data"];
        let emblems =
            |size: f32| div().row().gap(px(12.)).children(names.map(|name| Emblem::new(&Sign::of(name)).size(size)));
        let shuffled =
            div().row().gap(px(12.)).children((0..8).map(|emblem| Emblem::new(&Sign { emblem, ..Sign::of("Lab") })));
        let rose = Sign { hue: 2, ..sign("Atlas", Drawing::Contours) };
        let emblem = [
            Button::new("look-shuffle", "Shuffle").small().before(Icon::Shuffle),
            Button::new("look-reset", "Reset").small().quiet().disabled(true),
        ];
        let editor = look_editor(Band::new("look-band", &rose).detail("1 repo"), cx)
            .child(label_line("Color", [HuePicker::new("hue-rose", Some(2))], cx))
            .child(label_line("Emblem", emblem, cx));
        let more = Button::new("panel-more", "Name and repos").small().quiet().after(Icon::ChevronRight);
        let lines = [
            label_line("Color", [HuePicker::new("panel-hue", None)], cx),
            label_line("Band", [Button::new("panel-image", "Image…").small().quiet()], cx),
            sub_line("Zoom", [Stepper::new("panel-zoom", "Zoom", "120 %")], cx),
        ];
        let panel = look_panel(|_, _, _| {}, lines, more, cx);
        div()
            .col()
            .gap(px(14.))
            .child(bands)
            .child(emblems(size::EMBLEM))
            .child(emblems(size::EMBLEM_SMALL))
            .child(shuffled)
            .child(HuePicker::new("hue-auto", None))
            .child(editor)
            .child(panel)
            .text_color(cx.colors().text)
    }

    /// The checks of a pull request in a thread, one line for each state.
    fn checks(cx: &App) -> impl IntoElement {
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

    /// The work of a turn: the line that folds it, its tools one per line, then the line of the files it changed.
    fn changes() -> impl IntoElement {
        let tools = [
            ToolLine::new("tool-read", Icon::Eye, "Read").object("replay.rs").place(Some("crates/evals/src")),
            ToolLine::new("tool-edit", Icon::Edit, "Edited")
                .object("session.rs")
                .place(Some("crates/claude/src"))
                .end(div().child("+44 −12")),
            ToolLine::new("tool-run", Icon::Terminal, "Ran").object("cargo check").end("4s"),
            ToolLine::new("tool-failed", Icon::Terminal, "Ran")
                .object("cargo test -p evals")
                .state(LineState::Failed)
                .end("failed, code 101"),
            ToolLine::new("tool-declined", Icon::Terminal, "Ran")
                .object("rm -rf target")
                .state(LineState::Declined)
                .end("declined"),
            ToolLine::new("tool-live", Icon::Terminal, "Running").object("cargo test").state(LineState::Running),
        ];
        let chips = [("replay.rs", 148, 0), ("cases.rs", 96, 0), ("session.rs", 44, 12)]
            .into_iter()
            .enumerate()
            .map(|(index, (name, added, removed))| FileChip::new(("chip", index), name, added, removed));
        div()
            .col()
            .gap(px(4.))
            .child(
                WorkHead::new("work-head", "read 14 files, ran 5 commands, changed 7 files")
                    .lead(Some("Worked for 6m 12s")),
            )
            .child(WorkHead::new("work-group", "Read 6 files, ran 2 commands and 3 more").open(true))
            .children(tools)
            .child(
                TurnFiles::new("turn-files", 7, 412, 18)
                    .chips(chips.chain([FileChip::new("chip-more", "4 more", 0, 0)]))
                    .on_review(|_, _, _| {}),
            )
    }

    /// The mark at the sizes of the app, the name beside it and under it, and the waits.
    fn brand() -> Div {
        let marks = Self::line()
            .gap(px(18.))
            .items_end()
            .children([14., 18., 32., 56., 96.].map(Mark::new))
            .child(Mark::new(56.).edition(Edition::Dev));
        let names = Self::line()
            .gap(px(40.))
            .items_end()
            .child(Wordmark::new(40.))
            .child(Wordmark::new(72.).stacked())
            .child(Wordmark::new(40.).edition(Edition::Dev));
        let waits = Self::line().gap(px(18.)).children([14., 20., 32., 56.].map(|size| Waves::new().size(size)));
        div().col().gap(px(24.)).child(marks).child(names).child(waits)
    }

    /// The model of a page that the user reads: the head with its actions, the text, and the facts on the right.
    fn page(cx: &App) -> Div {
        let state = div().row().gap(px(7.)).child(Dot::new(Tone::Signal)).child("Safe fix");
        let place = page_link("page-link", "crates/engine/src/lanes.rs:212", cx).type_code();
        let title = div()
            .col()
            .child(div().type_page().child("The size of a turn is not known"))
            .child(div().mt(px(4.)).text_color(cx.colors().text_soft).child("ambiguous argument 'HEAD'"))
            .child(page_marks().child(state).child(place));
        let actions = [Button::new("page-ignore", "Ignore"), Button::new("page-fix", "Fix in a thread").primary()];
        let text = div()
            .col()
            .child(page_section("Proposed fix", cx))
            .child("Diff against the empty tree when the repo has no commit.");
        let facts = div()
            .col()
            .gap(px(6.))
            .child(page_section("Facts", cx).mb(px(6.)))
            .child(fact("Count", "14 times", cx))
            .child(fact("Part", "Engine", cx))
            .child(fact_action(
                "fact-ok",
                "Updates",
                "Up to date",
                false,
                Button::new("fact-check", "Check now").small(),
                cx,
            ))
            .child(fact_action(
                "fact-wrong",
                "Updates",
                "No answer",
                true,
                Button::new("fact-again", "Check now").small(),
                cx,
            ))
            .child(fact_group("Running operations", cx).child(div().type_code().child("git.diff")));
        div().col().gap(px(28.)).child(page_title(title, actions)).child(page_body(text, facts))
    }

    fn line() -> Div {
        div().row().flex_wrap().gap(px(10.))
    }

    fn palette(cx: &App) -> Div {
        let c = cx.colors();
        let colors = [
            ("window", c.window),
            ("pane", c.pane),
            ("raised", c.raised),
            ("hover", c.hover),
            ("active", c.active),
            ("line", c.line),
            ("line strong", c.line_strong),
            ("text", c.text),
            ("text soft", c.text_soft),
            ("text faint", c.text_faint),
            ("signal", c.signal),
            ("signal text", c.signal_text),
            ("claude", c.claude),
            ("dev build", c.dev_build),
            ("added", c.added),
            ("removed", c.removed),
            ("link", c.link),
            ("keyword", c.keyword),
            ("string", c.string),
            ("function", c.function),
            ("number", c.number),
            ("type", c.type_name),
            ("comment", c.comment),
        ];
        Self::line().children(colors.map(|(name, color)| {
            div()
                .col()
                .gap(px(4.))
                .w(px(84.))
                .child(div().h(px(34.)).rounded(px(6.)).border_1().border_color(c.line).bg(color))
                .child(div().type_small().text_color(c.text_soft).child(name))
        }))
    }
}

impl Render for Gallery {
    #[expect(clippy::too_many_lines, reason = "one block for each component")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let theme = cx.listener(|this, dark: &bool, _, cx| {
            this.look.dark = *dark;
            this.look.apply(cx);
        });
        let lines = code::highlight("typescript", SOURCE, &ui::Design::global(cx).syntax);
        let left = div()
            .col()
            .w(px(660.))
            .child(Self::part("Colors", Self::palette(cx), cx))
            .child(Self::part(
                "Text",
                div()
                    .col()
                    .gap(px(4.))
                    .child(div().type_page().child("Page title, 22 px"))
                    .child(div().type_title().child("Title, 14 px"))
                    .child(
                        div()
                            .type_message()
                            .child("Message, 14 px. The ragger deployed at 08:50 no longer writes the key."),
                    )
                    .child("Interface, 13 px")
                    .child(div().type_small().text_color(c.text_faint).child("Help, 12 px"))
                    .child(div().type_code().child("let code = 12.5; // Geist Mono != ligature")),
                cx,
            ))
            .child(Self::part(
                "Buttons",
                div()
                    .col()
                    .gap(px(10.))
                    .child(
                        Self::line()
                            .child(Button::new("b1", "Ship").primary())
                            .child(Button::new("b2", "Read rule"))
                            .child(Button::new("b3", "Decline").quiet())
                            .child(Button::new("b4", "Start review").before(Icon::Goal))
                            .child(Button::new("b5", "Opus 5.5").quiet().after(Icon::ChevronDown))
                            .child(Button::new("b6", "Run").primary().key("Enter")),
                    )
                    .child(
                        Self::line()
                            .child(Button::new("b7", "Small").small())
                            .child(Button::new("b8", "Busy").busy(true))
                            .child(Button::new("b9", "Disabled").disabled(true))
                            .child(Button::icon("b10", Icon::Sidebar, "Hide threads"))
                            .child(Button::icon("b11", Icon::Attach, "Attach file"))
                            .child(Button::icon("b12", Icon::Panel, "Panel").selected(true))
                            .child(Button::round("b13", Icon::ArrowUp, "Send")),
                    ),
                cx,
            ))
            .child(Self::part(
                "Controls",
                Self::line()
                    .gap(px(18.))
                    .child(Segmented::new("seg", self.segment).option("Diff").counted("Files", 3).on_pick({
                        let this = cx.weak_entity();
                        move |index, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.segment = index;
                                cx.notify();
                            });
                        }
                    }))
                    .child(Switch::new("sw", "Notifications", self.switch).on_toggle({
                        let this = cx.weak_entity();
                        move |on, _, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.switch = on;
                                cx.notify();
                            });
                        }
                    }))
                    .child(Switch::new("sw2", "Off", false))
                    .child(Waves::new())
                    .children([Tone::Signal, Tone::Good, Tone::Bad, Tone::Plain, Tone::Faint].map(Dot::new))
                    .child(Dot::new(Tone::Plain).hollow())
                    .child(div().row().gap(px(6.)).child("5h").child(Meter::new(42.).width(26.)).child("42%"))
                    .child(key_hint("Ctrl K", cx)),
                cx,
            ))
            .child(Self::part("Brand", Self::brand(), cx))
            .child(Self::part("Icons", Self::line().gap(px(14.)).children(Icon::ALL.iter().map(|i| icon(*i))), cx));
        let right = div()
            .col()
            .fill()
            .child(Self::part("Fields", Field::new(&self.field, "File").icon(Icon::Search).key("Ctrl P"), cx))
            .child(Self::part(
                "Question with a reason",
                Banner::new("banner-reason", "Remove “The excerpt stops at 280 characters”?")
                    .detail("The node cuts the text at 280 characters too, so this cut changes nothing.")
                    .stacked()
                    .child(Button::new("see", "View").quiet().small())
                    .child(Button::new("keep", "Keep").small())
                    .child(Button::new("remove", "Remove").primary().small()),
                cx,
            ))
            .child(Self::part(
                "Question and message",
                div()
                    .col()
                    .child(
                        Banner::new("banner", "Proposed rule for nodes/Ragger")
                            .child(Button::new("no", "Decline").quiet().small())
                            .child(Button::new("read", "Read rule").small()),
                    )
                    .child(
                        div()
                            .p(px(12.))
                            .bg(c.raised)
                            .border_1()
                            .border_color(c.line_strong)
                            .rounded(px(size::RADIUS_CARD))
                            .child(text_area(&self.area, "Message")),
                    ),
                cx,
            ))
            .child(Self::part(
                "Rows",
                div()
                    .col()
                    .child(Row::new("r1").start(icon(Icon::Pull)).child("Reviews").end(div().text_color(c.signal_text).child("5")))
                    .child(Row::new("r2").start(icon(Icon::Plus)).child("New thread").end(key_hint("Ctrl N", cx)).on_click(|_, _, _| {}))
                    .child(
                        Row::new("r3")
                            .selected(true)
                            .start(Dot::new(Tone::Signal))
                            .py(px(5.))
                            .child(two_lines("Support bot, truncated pages", "custom-nodes, ready to ship", cx)),
                    ),
                cx,
            ))
            .child(Self::part("Color marks", Self::hues(cx), cx))
            .child(Self::part("Workspace signs", Self::signs(cx), cx))
            .child(Self::part(
                "Subjects and the lens",
                div()
                    .card(cx)
                    .child(
                        div().row().h(px(size::TAB_BAR)).px(px(4.)).border_b_1().border_color(c.line).child(
                            ChipBand::new(vec![
                                Chip::new("chip-pr", Icon::Pull, "PR #7", cx.listener(|this, _, _, cx| { this.tab = 0; cx.notify() })).selected(self.tab == 0).on_close("chip-pr-close", |_, _, _| {}),
                                Chip::new("chip-code", Icon::Folder, "Code", cx.listener(|this, _, _, cx| { this.tab = 1; cx.notify() })).count(3).selected(self.tab == 1).on_close("chip-code-close", |_, _, _| {}),
                            ])
                            .add(Button::icon("add", Icon::Plus, "Add to thread").small(), None),
                        ),
                    )
                    .child({
                        let (glyph, label) = if self.tab == 0 { (Icon::Pull, "PR #7") } else { (Icon::Folder, "Code") };
                        LensHead::new(
                            Button::icon("back", Icon::ArrowLeft, "Back").small(),
                            Button::icon("forward", Icon::ArrowRight, "Forward").small().disabled(true),
                            glyph,
                            label,
                        )
                        .detail((self.tab == 0).then_some("Retry the webhooks once"))
                        .actions([Button::new("ship", "Ship").primary().into_any_element()])
                        .end([
                            Button::icon("expand", Icon::Expand, "Full width").small(),
                            Button::icon("close", Icon::Close, "Close panel").small(),
                        ])
                    })
                    .child(div().col().py(px(6.)).children(SOURCE.split('\n').enumerate().map(|(index, text)| {
                        let kind = [LineKind::Same, LineKind::Same, LineKind::Added, LineKind::Added, LineKind::Removed, LineKind::Same][index];
                        let number = index as u32 + 1;
                        code::line(
                            index,
                            code::Line {
                                old: (kind != LineKind::Added).then_some(number),
                                new: (kind != LineKind::Removed).then_some(number),
                                kind,
                                text: text.to_string().into(),
                                runs: lines.get(index).cloned(),
                                both: true,
                                lit: false,
                            },
                            cx,
                        )
                    }))),
                cx,
            ))
            .child(Self::part("Page", Self::page(cx), cx))
            .child(Self::part(
                "Markdown",
                markdown("md", "The node looks for `full_text`. **Two causes**:\n\n1. the 08:50 deploy\n2. a missing key\n\n```rust\nlet page = read(id)?;\n```", cx),
                cx,
            ))
            .child(Self::part(
                "Command to copy",
                div()
                    .col()
                    .gap(px(8.))
                    .child(command_line("command", "claude update", cx))
                    .child(div().row().child(CopyButton::new("copy", "claude update", "Copy command").label())),
                cx,
            ))
            .child(Self::part(
                "Menu and toast",
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(16.))
                    .child(
                        Menu::new("menu")
                            .title("Permissions")
                            .item("Auto", |_, _, _| {}).detail("Asks before a risky command").checked(self.menu)
                            .item("Plan", |_, _, _| {}).detail("Changes no file")
                            .item("Copy", |_, _, _| {}).icon(Icon::Copy).key("Ctrl C").apart(),
                    )
                    .child(
                        Menu::new("message-actions")
                            .width(300.)
                            .item("Edit and rerun", |_, _, _| {}).icon(Icon::Edit).key("E")
                            .detail("The new text replaces this one")
                            .item("Resume from here", |_, _, _| {}).icon(Icon::Restore).key("R")
                            .detail("Stop Claude first").disabled(true)
                            .item("New thread from here", |_, _, _| {}).icon(Icon::Branch).key("N")
                            .detail("This thread stays as is"),
                    )
                    .child(
                        Toast::new("toast", Tone::Signal, "PR #12 to review", "nodes, 4 files, +63 −2")
                            .child(Button::new("later", "Later").quiet().small())
                            .child(Button::new("go", "Start review").small()),
                    ),
                cx,
            ));
        div()
            .id("page")
            .size_full()
            .type_body()
            .bg(c.pane)
            .text_color(c.text)
            .overflow_y_scroll()
            .px(px(32.))
            .pb(px(40.))
            .child(
                div().row().justify_between().pt(px(24.)).child(div().type_page().child("Design system")).child(
                    Segmented::new("theme", usize::from(!self.look.dark))
                        .option("Dark")
                        .option("Light")
                        .on_pick(move |index, window, cx| theme(&(index == 0), window, cx)),
                ),
            )
            .child(div().flex().gap(px(40.)).child(left).child(right))
            .child(self.chat(cx))
            .when(window.viewport_size().width < px(900.), |el| el.child("Widen the window"))
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let look = Look { dark: !args.iter().any(|arg| arg == "--light"), ..Look::default() };
    if let Some(at) = args.iter().position(|arg| arg == "--image") {
        let path = args.get(at + 1).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("give a file after --image"))?;
        let mut stage = stage::Stage::new(look)?;
        stage.open((1440., 2800.), |window, cx| Gallery::new(look, window, cx))?;
        return stage.save(&path);
    }
    gpui_kit::application().with_assets(ui::Assets).run(move |cx| {
        if let Err(error) = ui::init(look, cx) {
            eprintln!("{error}");
            return cx.quit();
        }
        gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| Gallery::new(look, window, cx))
            .detach_and_log_err(cx);
    });
    Ok(())
}
