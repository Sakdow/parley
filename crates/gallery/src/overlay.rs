//! What opens over a page, the notice of the sidebar, and what a step of a work gave.

use ui::prelude::*;

/// The window that asks, with a ticket that it recognized.
pub fn ask(cx: &App) -> impl IntoElement {
    let named = named_card(
        Some(WorkMark::ticket(Icon::Bug, "nodes")),
        "Retry the webhooks once",
        "Nothing missing in the ticket",
        "SHOP-12, nodes",
        cx,
    );
    let foot = message_foot(
        vec![Button::icon("ask-attach", Icon::Plus, "Attach").small().quiet().into_any_element()],
        vec![Button::new("ask-open", "Open").primary().key("Enter").into_any_element()],
    );
    let acts = [Button::new("ask-claude", "Ask Claude"), Button::new("search-files", "Search in files").quiet()];
    let nothing = nothing_here("Nothing has this name.", acts, cx);
    div().col().gap(px(12.)).child(ask_card("SHOP-12", Some(named.into_any_element()), foot, cx)).child(nothing)
}

/// What Claude has in mind: the bar of the parts, then lines that open.
pub fn context(cx: &App) -> impl IntoElement {
    let part = |name, share, words: &'static str| ContextPart {
        name,
        share,
        words: words.into(),
        detail: "Read at the start".into(),
    };
    let parts =
        vec![part("The conversation", 0.18, "18%"), part("Rules and skills", 0.06, "6%"), part("Tools", 0.03, "3%")];
    let rules = vec![
        PanelLine::new("panel-rule", "CLAUDE.md").end("12 kB").detail("nodes").into_any_element(),
        PanelLine::new("panel-more", "4 personal rules")
            .chevron(Icon::ChevronDown)
            .on_click(|_, _, _| {})
            .into_any_element(),
    ];
    let server = tool_line(
        "tickets",
        true,
        tool_state(("panel-tool", 0), "Works".into(), false, cx),
        Switch::new("panel-switch", "tickets in this thread", true),
        cx,
    );
    let keep = text_link("panel-keep", "Use for new threads", None, cx);
    let content = div()
        .col()
        .child(context_bar(parts, Button::new("panel-fresh", "Start fresh").small(), cx))
        .child(panel_group("Rules", None, rules, cx))
        .child(panel_group("Tools", Some(keep.into_any_element()), vec![server.into_any_element()], cx));
    div().relative().h(px(420.)).w(px(420.)).child(side_panel("panel", "Claude’s context", |_, _, _| {}, content, cx))
}

/// The dialog that asks one thing, a limit, and the notice at the bottom of the sidebar.
pub fn small(cx: &App) -> impl IntoElement {
    let text = markdown("dialog-rule", "Run the tests of a package from its folder.", cx);
    let acts = vec![
        Button::new("dialog-no", "Decline").quiet().into_any_element(),
        Button::new("dialog-yes", "Save").primary().into_any_element(),
    ];
    let content =
        vec![dialog_text(text, cx).into_any_element(), dialog_note("In nodes/CLAUDE.md", cx).into_any_element()];
    let limits = div()
        .col()
        .w(px(300.))
        .child(limit_line("5 hours", 20., false, "Starts again at 14:00", cx))
        .child(limit_line("Week", 100., true, "Starts again on Friday", cx))
        .child(drop_line("This thread", "18%", cx));
    let notices = div()
        .col()
        .gap(px(12.))
        .w(px(size::SIDEBAR))
        .child(
            Notice::new("notice-new", "New PR to review", "Keep the whole text of a page")
                .asks()
                .detail("camille, pages #42, 14 files")
                .more(2)
                .on_open(|_, _, _| {})
                .child(Button::new("notice-start", "Start review").small())
                .child(Button::new("notice-later", "Later").small().quiet()),
        )
        .child(Notice::new("notice-works", "Claude reads PR #42", "You can stay here.").mark(Waves::new()));
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(px(24.))
        .child(dialog("gallery-dialog", "Remember this for nodes?", 480., content, acts, cx))
        .child(limits)
        .child(notices)
}

/// The steps of a work on one line, then what one step gave.
pub fn result(cx: &App) -> impl IntoElement {
    let line = StepLine::new("gallery-line")
        .step(Icon::Ticket, "Read", StepLook::Done)
        .step(Icon::Plan, "Plan", StepLook::Old)
        .step(Icon::Code, "Code", StepLook::Works)
        .step(Icon::Test, "Test", StepLook::Waits)
        .step(Icon::Eye, "Review", StepLook::Failed)
        .step(Icon::Pull, "Ship", StepLook::Later);
    let write = Button::new("plan-write", "Change").small().quiet();
    let files = ["src/webhooks/retry.ts".to_string(), "test/retry.test.ts".to_string()];
    let tint = cx.colors().added;
    div()
        .col()
        .child(div().row().pb(px(12.)).child(line))
        .child(result_bar("Plan of 2 steps", [Button::new("result-copy", "Copy").small().into_any_element()], cx))
        .child(old_band("result-old", "The ticket changed after this plan", cx))
        .child(plan_step(1, "Wait two seconds, then send the webhook again.", &files, write, cx))
        .child(result_title("Tests", None, cx))
        .child(result_fact(Icon::Check, tint, "7 of 7 scenarios pass", cx))
        .child(file_place("test/retry.test.ts:41", cx))
        .child(parting(Icon::Plan, "Plan", cx))
        .child(said("result-said", "Use the delay of the settings.", Vec::new(), cx))
        .child(
            TaskCard::new("result-task", "What Claude got", "The ticket and its comments").opens(false, |_, _, _| {}),
        )
        .child(result_none("result-none", "Writer is at it. The result comes here.", cx))
}
