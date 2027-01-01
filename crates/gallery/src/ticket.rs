//! The parts of the tickets: the rows of the list, what a ticket says, its fields, and the steps of a work.

use ui::prelude::*;

const WIDTH: f32 = 660.;

fn nothing() -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    |_, _, _| {}
}

pub fn rows(cx: &App) -> impl IntoElement {
    let hues = cx.colors().hues;
    let row = |id: &'static str, glyph, title: &'static str, state: &'static str, hue| {
        TicketRow::new(id, WorkMark::ticket(glyph, "nodes"), title, state, hue).key("SHOP-12").on_state(nothing())
    };
    let switch = Switch::new("gallery-plan", "Claude plans the new ones alone", true);
    div()
        .col()
        .child(board_title("Yours", Some(3), cx).child(end_switch("Claude plans the new ones alone", switch, cx)))
        .child(
            row("gallery-ticket-1", Icon::Bug, "Retry the webhooks once", "In progress", hues.blue)
                .says("Codes")
                .works(true),
        )
        .child(
            row("gallery-ticket-2", Icon::Ticket, "Split the long pages", "To do", cx.colors().text_faint)
                .says("1 question for you")
                .waits(true),
        )
        .child(
            row("gallery-ticket-3", Icon::Bug, "Upgrade the parser", "To do", cx.colors().text_faint)
                .tag(Some("High"))
                .says("Written 2 days ago")
                .selected(true)
                .child(Button::new("gallery-start", "Start").on_click(nothing())),
        )
}

pub fn page(cx: &App) -> impl IntoElement {
    let facts = [
        SubjectFact::new("gallery-author", "Camille wrote it on 12 May").icon(Icon::Edit),
        SubjectFact::new("gallery-links", "2 links").icon(Icon::Link).on_click(nothing()),
    ];
    let question = question_line(
        0,
        "Does a webhook that fails two times stop?",
        write_box(ticket_quiet("Your answer", cx), false, None::<Div>, cx),
        Some(Button::new("gallery-ask", "Ask Camille").on_click(nothing())),
        nothing(),
    );
    let links = [
        TicketLinkRow::new("gallery-link", "The queue keeps the failed calls", "Done")
            .lead("blocks", "SHOP-9")
            .hue(cx.colors().added),
        TicketLinkRow::new("gallery-file", "calls.csv", "12 kB").icon(Icon::Attach),
    ];
    let talk = TicketTalk::new("gallery-talk", "Camille", "yesterday", "The second call comes too fast.")
        .reply(Button::new("gallery-reply", "Reply").small().quiet());
    let held = talk_state("Leaves for Jira in 4 s", false, Button::new("gallery-undo", "Undo").small(), cx);
    let failed = talk_state("It did not leave.", true, Button::new("gallery-again", "Send again").small(), cx);
    div()
        .col()
        .w(px(WIDTH))
        .child(ticket_facts(facts, Button::new("gallery-comment", "Comment").before(Icon::Message)))
        .child(question_card(
            "The ticket leaves 1 question",
            Button::new("gallery-copy", "Copy").quiet(),
            [question],
            cx,
        ))
        .child(ticket_section("Links", cx))
        .child(ticket_rows(links))
        .child(ticket_fold("gallery-checks", "Checklist", "1 of 2", true, cx))
        .child(check_line(true, "See the second call", cx))
        .child(check_line(false, "Wait before the second call", cx))
        .child(talk)
        .child(TicketTalk::new("gallery-held", "You", "", "I look at it.").child(held))
        .child(TicketTalk::new("gallery-failed", "You", "", "I look at it.").child(failed))
}

pub fn fields(cx: &App) -> impl IntoElement {
    let own = [
        FieldRow::new("Status", "In progress").dot(cx.colors().hues.blue).menu(None::<Div>, nothing()),
        FieldRow::new("Owner", "Camille").face(true).menu(None::<Div>, nothing()),
        FieldRow::new("Assignee", "Nobody").faint(true).menu(None::<Div>, nothing()),
    ];
    let read = [FieldRow::new("Priority", "High"), FieldRow::new("Sprint", "Sprint 12")];
    let foot = field_foot([text_link("gallery-jira", "Open in Jira", Some(Icon::External), cx)], cx);
    div().w(px(224.)).child(field_column(field_card(own, cx), [field_group(read)], foot))
}

/// What a step gave: a fact with names of the code, and the runs of its tests.
pub fn result(cx: &App) -> impl IntoElement {
    let mark = |good: bool| {
        let c = cx.colors();
        let (glyph, hue) = if good { (Icon::Check, c.added) } else { (Icon::Close, c.removed) };
        icon(glyph).size(px(size::ICON)).text_color(hue)
    };
    let words = [
        result_note("PR #42,", cx).into_any_element(),
        code_word("fix/retry-once"),
        result_note("into", cx).into_any_element(),
        code_word("main"),
    ];
    let answer = |id: &'static str, question: &'static str, answer: &'static str| {
        ResultLine::new(id, mark(true), question).end("14:02").child(result_strong(answer, cx)).into_any_element()
    };
    let answers = [
        answer("gallery-asked-1", "How many times does it try again?", "One time"),
        answer("gallery-asked-2", "How long does it wait?", "Two seconds"),
    ];
    div()
        .col()
        .w(px(WIDTH))
        .child(result_words(words, cx))
        .child(result_label("Runs", Some(code_word("npm test")), cx))
        .child(run_line("gallery-run-1", mark(false), "14:02", "First version", "3 pass, 1 fail", cx))
        .child(run_line("gallery-run-2", mark(true), "14:09", "Corrected version", "4 pass", cx))
        .child(ticket_section("What Claude asked", cx).child(ticket_answers(answers, cx)))
}

/// The box that starts Claude, then the steps that it follows.
pub fn steps(cx: &App) -> impl IntoElement {
    let track = track_line("gallery-track", [Icon::Plan, Icon::Code, Icon::Eye], "3 steps, stops once for you", cx);
    let ends = [
        Button::new("gallery-later", "Keep for later"),
        Button::new("gallery-go", "Start").primary().key("Ctrl Enter"),
    ];
    let dock = dock_box(ticket_quiet("Tell Claude what the ticket does not say", cx), false, track, ends, cx);
    let card = |id: &'static str, shape, text: &'static str, stops: bool| {
        let (name, face) = (id, AgentFace::new(shape, None));
        FlowCard::new(format!("gallery-{id}"), face, name, "", text)
            .stops(stops, nothing())
            .on_click(nothing())
            .into_any_element()
    };
    let gap = |at| flow_gap(at, nothing(), None::<Div>, cx).into_any_element();
    let cards = [
        card("Plan", FaceShape::Planner, "Read the ticket and write the plan", true),
        gap(0),
        card("Code", FaceShape::Writer, "Write the change and its tests", false),
        gap(1),
        card("Review", FaceShape::Reviewer, "Find the problems of the change", false),
        gap(2),
    ];
    let add = Button::new("gallery-add", "Add a step").before(Icon::Plus).quiet();
    let flow = flow_page(cards, [(2, 1, SharedString::from("3 max"))], add, false, cx);
    div().col().gap(px(28.)).w(px(WIDTH)).child(dock).child(flow)
}

/// The sprint of a team: its tabs, its line, its squares, its groups, then an empty list.
pub fn sprint(cx: &App) -> impl IntoElement {
    let hues = cx.colors().hues;
    let colors = [cx.colors().added, hues.blue, cx.colors().text_faint];
    let square = |at: usize| SprintSquare {
        name: format!("SHOP-{at}").into(),
        color: colors[at / 4 % colors.len()],
        away: at % 5 == 4,
    };
    let tabs = Segmented::new("gallery-tabs", 1).option("Mine").option("Orbit").option("Others");
    let follow = Button::icon("gallery-follow", Icon::Plus, "Follow another team").quiet();
    let more = MoreTabs::new("gallery-more").tab("Atlas", 3, nothing()).tab("Lab", 0, nothing());
    let find = Button::new("gallery-find", "Search").before(Icon::Search);
    let name = SprintName::new("gallery-sprint", "Sprint 12")
        .menu(|menu| menu.item("Sprint 12", nothing()).checked(true).item("Sprint 13", nothing()));
    let team =
        |id: &'static str, name: &'static str, place: &'static str| TeamPick::new(id, name, place).on_click(nothing());
    let teams = div()
        .col()
        .w(px(280.))
        .child(team("gallery-orbit", "Orbit", "Shop").selected(true))
        .child(team("gallery-atlas", "Atlas", "No sprints"))
        .child(menu_end(team("gallery-teams", "Teams and statuses", "Settings"), cx));
    let squares =
        SprintSquares::new("gallery-squares", "4 finished, 4 in progress, 4 to do").squares((0..12).map(square));
    let status = |id: &'static str, name: &'static str, on| {
        StatusChip::new(id, name, if on { hues.blue } else { cx.colors().text_faint }, on).on_click(nothing())
    };
    let chips = [status("gallery-end-1", "In Preprod", true), status("gallery-end-2", "In progress", false)];
    div()
        .col()
        .child(tabs_head("Tickets", tabs, [more.into_any_element(), follow.into_any_element()], find))
        .child(sprint_bar(name, "8 to 24 December", "5 days left", cx))
        .child(squares)
        .child(ticket_group("In progress", 4, "2 of yours", None::<Div>, cx))
        .child(group_fold("gallery-finished", "Finished", 4, false, nothing(), cx))
        .child(div().row().gap(px(8.)).p(px(12.)).children(chips).child(step_marks([Icon::Plan, Icon::Code], cx)))
        .child(teams)
        .child(calm_none("gallery-none", "Nothing in this sprint", "A ticket shows when the team adds it."))
}
