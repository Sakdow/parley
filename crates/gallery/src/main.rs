//! Shows all the components of the design system. `--image <file>` draws the page without a window, and
//! `--from <points>` says where the image starts.

extern crate gpui_kit as gpui;

mod app;
mod board;
mod crew;
mod map;
mod moments;
mod overlay;
mod pages;
mod picture;
mod pixels;
mod pull;
mod round;
mod sign;
mod subject;
mod talk;
mod team;
mod text;
mod ticket;
mod todo;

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
    /// Where an image of the page starts, because an image cannot hold all of it.
    from: f32,
    segment: usize,
    switch: bool,
    tab: usize,
    menu: bool,
    field: Entity<InputState>,
    area: Entity<TextareaState>,
    queued: Entity<TextareaState>,
    pictures: Vec<Entity<Picture>>,
    picture_block: Entity<Picture>,
    crew: crew::Fields,
    todo: (FocusHandle, Entity<TextareaState>),
    viewers: Vec<Entity<PictureViewer>>,
}

impl Gallery {
    fn new(look: Look, from: f32, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self {
            look,
            from,
            segment: 0,
            switch: true,
            tab: 1,
            menu: true,
            field: cx.new(|cx| InputState::new(window, cx).placeholder("Go to file")),
            area: cx.new(|cx| TextareaState::new(window, cx).placeholder("Ask, / for a skill, @ for a file")),
            queued: cx.new(|cx| {
                TextareaState::new(window, cx).default_value("Do the same for Claude’s answers, in Markdown.")
            }),
            pictures: picture::load(cx),
            picture_block: picture::load_block(cx),
            crew: crew::Fields::new(window, cx),
            todo: (cx.focus_handle(), cx.new(|cx| TextareaState::new(window, cx).placeholder("New todo"))),
            viewers: picture::load_viewers(cx),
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
            .child(QueuedMessage::new("queued-file", "Then:", "").files(Some("readme.md")))
            .child(
                QueuedMessage::new("queued", "Then:", "Run clippy and all the tests.").files(Some("3 files")).actions(
                    [
                        Button::icon("queued-edit-1", Icon::Edit, "Edit").small().quiet(),
                        Button::icon("queued-now-1", Icon::ArrowUp, "Send now").small().quiet(),
                        Button::icon("queued-remove-1", Icon::Close, "Remove from queue").small().quiet(),
                    ],
                ),
            );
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
                    .child(Self::part("Check rows", pull::check_rows(cx), cx))
                    .child(Self::part("Work of a turn", Self::changes(), cx))
                    .child(Self::part("Files of a PR", pull::files(), cx))
                    .child(Self::part("Agents", team::team(), cx))
                    .child(Self::part("PR checks", pull::checks(cx), cx))
                    .child(Self::part("Tags", tags, cx)),
            )
            .child(
                column()
                    .child(Self::part("Queued messages", queued, cx))
                    .child(Self::part("Failed command output", output, cx))
                    .child(Self::part("Image in a thread", picture::block(&self.picture_block, cx), cx)),
            )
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
                EventLine::new("work-head", Icon::Code, "Read 14 files, ran 5 commands, changed 7 files")
                    .who(Some("6m 12s".into()))
                    .at(Some("9:12".into()))
                    .folds(false)
                    .on_click(|_, _, _| {}),
            )
            .child(
                EventLine::new("asked", Icon::Ask, "Which cache does the search use?")
                    .under("You answered: Memory")
                    .at(Some("9:31".into()))
                    .on_click(|_, _, _| {}),
            )
            .child(
                EventLine::new("work-group", Icon::Search, "Read 6 files, ran 2 commands and 3 more")
                    .folds(true)
                    .on_click(|_, _, _| {}),
            )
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

    /// The pages of lists, at the width that they have in the app, and what leads to them.
    fn boards(cx: &App) -> Div {
        let small = div()
            .col()
            .flex_none()
            .w(px(size::SIDEBAR + 8.))
            .child(Self::part("Sidebar", board::sidebar(cx), cx))
            .child(Self::part("Path in the top bar", board::paths(), cx));
        let wide = div()
            .col()
            .fill()
            .child(Self::part("Page of lists", board::work(cx), cx))
            .child(Self::part("Marks of a work", board::marks(), cx))
            .child(Self::part("Head of a pull request", subject::pull(cx), cx))
            .child(Self::part("Head of a ticket", subject::ticket(cx), cx))
            .child(Self::part("Rows of tickets", ticket::rows(cx), cx))
            .child(Self::part("Sprint of a team", ticket::sprint(cx), cx))
            .child(Self::part("What a ticket says", ticket::page(cx), cx))
            .child(Self::part("Fields of a ticket", ticket::fields(cx), cx))
            .child(Self::part("Result of a step", ticket::result(cx), cx))
            .child(Self::part("Start of a ticket, and its steps", ticket::steps(cx), cx))
            .child(Self::part("What the user just did", board::lines(), cx))
            .child(Self::part("Files and worktrees", pages::code(cx), cx))
            .child(Self::part("Rows of the settings", pages::settings(cx), cx))
            .child(Self::part("Theme, sample and slider", pages::looks(cx), cx))
            .child(Self::part("Setup", pages::setup(cx), cx))
            .child(Self::part("App errors", pages::faults(cx), cx))
            .child(Self::part("Window that asks", overlay::ask(cx), cx))
            .child(Self::part("Context of Claude", overlay::context(cx), cx))
            .child(Self::part("Dialog, limits and notices", overlay::small(cx), cx))
            .child(Self::part("Result of a step", overlay::result(cx), cx))
            .child(Self::part("Rows of pull requests", round::rows(cx), cx))
            .child(Self::part("What a pull request asks, and its facts", round::cards(cx), cx))
            .child(Self::part("Steps of a review", round::steps(cx), cx))
            .child(Self::part("Comments of a review", round::comments(cx), cx))
            .child(Self::part("Send of a review", round::send(cx), cx))
            .child(Self::part("Discussion, and the files of a pull request", round::talk(cx), cx))
            .child(Self::part("Map of a pull request", map::surface(cx), cx))
            .child(Self::part("What the map says of a change, a part and a comment", map::cards(cx), cx));
        div().flex().gap(px(40.)).child(small).child(wide)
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
                    .child(key_hint("Ctrl K", cx))
                    .child(whole_label("Whole or not at all"))
                    .child(div().w(px(40.)).child(whole_label("Whole or not at all"))),
                cx,
            ))
            .child(Self::part("Brand", Self::brand(), cx))
            .child(Self::part("Icons", Self::line().gap(px(14.)).children(Icon::ALL.iter().map(|i| icon(*i))), cx))
            .child(Self::part("File icons", pull::file_icons(), cx));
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
                    .child(
                        Row::new("r1")
                            .start(icon(Icon::Pull))
                            .child("Reviews")
                            .end(div().text_color(c.signal_text).child("5")),
                    )
                    .child(Row::new("r2").start(icon(Icon::Plus)).child("New thread").on_click(|_, _, _| {}))
                    .child(Row::new("r2-code").start(icon(Icon::Folder)).child("Code").end(key_hint("Ctrl E", cx)))
                    .child(Row::new("r3").selected(true).start(Dot::new(Tone::Signal)).py(px(5.)).child(two_lines(
                        "Support bot, truncated pages",
                        "custom-nodes, ready to ship",
                        cx,
                    ))),
                cx,
            ))
            .child(Self::part("Drawings of points", pixels::page(cx), cx))
            .child(Self::part("Limits of the plan", pixels::limits(cx), cx))
            .child(Self::part("New version", app::updates(cx), cx))
            .child(Self::part("Engine that stops", app::engine(), cx))
            .child(Self::part("Minutes of the agents", moments::activity(window, cx), cx))
            .child(Self::part("Commits of a branch", moments::commits(cx), cx))
            .child(Self::part("Pause of a conversation", talk::pause(), cx))
            .child(Self::part("Line under the message box", talk::foot(cx), cx))
            .child(Self::part("What a tool got and gave back", talk::tool(cx), cx))
            .child(Self::part("Summary of the older messages", talk::summary(), cx))
            .child(Self::part("Branch beside a conversation", moments::stems(window, cx), cx))
            .child(Self::part("Tests of a run", moments::tests(cx), cx))
            .child(Self::part("Creatures of the errors", moments::creatures(), cx))
            .child(Self::part("Empty page", moments::calm(), cx))
            .child(Self::part("Color marks", sign::hues(cx), cx))
            .child(Self::part("Workspace signs", sign::signs(cx), cx))
            .child(Self::part("Faces of the agents", crew::faces(), cx))
            .child(Self::part("Agents, steps and lists", crew::agents(cx), cx))
            .child(Self::part("Conversation with an agent", crew::talk(&self.crew, cx), cx))
            .child(Self::part("Page of an agent", crew::sheet(&self.crew, window, cx), cx))
            .child(Self::part("Questions of Claude", crew::questions(&self.crew, window, cx), cx))
            .child(Self::part(
                "Subjects and the lens",
                div()
                    .card(cx)
                    .child(
                        div().row().h(px(size::TAB_BAR)).px(px(4.)).border_b_1().border_color(c.line).children([
                            Chip::new(
                                "chip-pr",
                                Icon::Pull,
                                "PR #7",
                                cx.listener(|this, _, _, cx| {
                                    this.tab = 0;
                                    cx.notify()
                                }),
                            )
                            .selected(self.tab == 0)
                            .on_close("chip-pr-close", |_, _, _| {}),
                            Chip::new(
                                "chip-code",
                                Icon::Folder,
                                "Code",
                                cx.listener(|this, _, _, cx| {
                                    this.tab = 1;
                                    cx.notify()
                                }),
                            )
                            .count(3)
                            .selected(self.tab == 1)
                            .on_close("chip-code-close", |_, _, _| {}),
                        ]),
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
                        let kind = [
                            LineKind::Same,
                            LineKind::Same,
                            LineKind::Added,
                            LineKind::Added,
                            LineKind::Removed,
                            LineKind::Same,
                        ][index];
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
            .child(Self::part("Images", picture::page(&self.pictures, cx), cx))
            .child(Self::part("Image viewer", picture::viewers(&self.viewers, cx), cx))
            .child(Self::part("Page Todo", todo::page(&self.todo.0, &self.todo.1, cx), cx))
            .child(Self::part("Markdown", text::page(cx), cx))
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
                            .item("Auto", |_, _, _| {})
                            .detail("Asks before a risky command")
                            .checked(self.menu)
                            .item("Plan", |_, _, _| {})
                            .detail("Changes no file")
                            .item("Copy", |_, _, _| {})
                            .icon(Icon::Copy)
                            .key("Ctrl C")
                            .apart(),
                    )
                    .child(
                        Menu::new("message-actions")
                            .width(300.)
                            .item("Edit and rerun", |_, _, _| {})
                            .icon(Icon::Edit)
                            .key("E")
                            .detail("The new text replaces this one")
                            .item("Resume from here", |_, _, _| {})
                            .icon(Icon::Restore)
                            .key("R")
                            .detail("Stop Claude first")
                            .disabled(true)
                            .item("New thread from here", |_, _, _| {})
                            .icon(Icon::Branch)
                            .key("N")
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
                div()
                    .row()
                    .justify_between()
                    .mt(px(-self.from))
                    .pt(px(24.))
                    .child(div().type_page().child("Design system"))
                    .child(
                        Segmented::new("theme", usize::from(!self.look.dark))
                            .option("Dark")
                            .option("Light")
                            .on_pick(move |index, window, cx| theme(&(index == 0), window, cx)),
                    ),
            )
            .child(div().flex().gap(px(40.)).child(left).child(right))
            .child(self.chat(cx))
            .child(Self::boards(cx))
            .when(window.viewport_size().width < px(900.), |el| el.child("Widen the window"))
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let look = Look { dark: !args.iter().any(|arg| arg == "--light"), ..Look::default() };
    if let Some(at) = args.iter().position(|arg| arg == "--image") {
        let path = args.get(at + 1).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("give a file after --image"))?;
        let from = args.iter().position(|arg| arg == "--from").and_then(|at| args.get(at + 1)?.parse().ok());
        let mut stage = stage::Stage::new(look)?;
        stage.open((1440., 7000.), |window, cx| Gallery::new(look, from.unwrap_or_default(), window, cx))?;
        return stage.save(&path);
    }
    gpui_kit::application().with_assets(ui::Assets).run(move |cx| {
        if let Err(error) = ui::init(look, cx) {
            eprintln!("{error}");
            return cx.quit();
        }
        gpui_kit::open_window(WindowOptions::default(), cx, move |window, cx| Gallery::new(look, 0., window, cx))
            .detach_and_log_err(cx);
    });
    Ok(())
}
