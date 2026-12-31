//! The agents, their profiles, their messages, and the questions that Claude asked.

use gpui_kit::component::input::{InputState, TextareaState};
use ui::prelude::*;

/// The texts that the user can change on the page.
pub struct Fields {
    name: Entity<InputState>,
    does: Entity<InputState>,
    prompt: Entity<TextareaState>,
    write: Entity<TextareaState>,
    answer: Entity<TextareaState>,
}

impl Fields {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let mut line = |text: &str| cx.new(|cx| InputState::new(window, cx).default_value(text.to_string()));
        let (name, does) = (line("QA writer"), line("Writes the guide of the manual tests"));
        let mut area =
            |hint: &'static str| cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).placeholder(hint));
        Self {
            name,
            does,
            prompt: area("Who it is, what it checks, what it never does"),
            write: area("Write to Writer"),
            answer: area("Your own answer"),
        }
    }
}

fn face(shape: FaceShape, hue: Option<usize>) -> AgentFace {
    AgentFace::new(shape, hue)
}

/// Each shape awake, then asleep, then the hues.
pub fn faces() -> impl IntoElement {
    let row = |awake: bool| {
        let faces = FaceShape::ALL.into_iter().map(move |shape| face(shape, None).size(32.).awake(awake));
        div().row().flex_wrap().gap(px(14.)).children(faces)
    };
    let hues = (0..5).map(|hue| face(FaceShape::Ghost, Some(hue)).size(32.).awake(true));
    div().col().gap(px(12.)).child(row(true)).child(row(false)).child(div().row().gap(px(14.)).children(hues))
}

pub fn agents(cx: &App) -> impl IntoElement {
    let lead = face(FaceShape::Lead, None).awake(true);
    let writer = || face(FaceShape::Writer, None);
    div()
        .col()
        .max_w(px(380.))
        .child(split_title("Lists for a ticket", true, cx))
        .child(PickLine::new("pick-list", "End to end").tag(Some("New tickets")).track(vec![
            Icon::Plan,
            Icon::Code,
            Icon::Test,
            Icon::Eye,
            Icon::Pull,
        ]))
        .child(PickLine::new("pick-step", "Review").icon(Icon::Eye).side("Reviewer").selected(true))
        .child(PickLine::new("pick-goes", "QA guide").icon(Icon::Flag).side("In no list yet").goes())
        .child(PickLine::add("pick-add", "New step"))
        .child(split_none("No step uses it yet.", cx))
        .child(split_title("At work", false, cx))
        .child(
            RoomTitle::new("folded", WorkMark::thread(), "Bench of the big files")
                .count(3)
                .folded(true)
                .works(true)
                .tight(true)
                .on_fold(|_, _, _| {}),
        )
        .child(
            RoomTitle::new("folded-asks", WorkMark::thread(), "Read the pages without a network")
                .count(5)
                .folded(true)
                .asks(true)
                .tight(true)
                .on_fold(|_, _, _| {}),
        )
        .child(
            RoomTitle::new("open", WorkMark::ticket(Icon::Bug, "nodes"), "Retry the webhooks once")
                .tight(true)
                .on_fold(|_, _, _| {}),
        )
        .child(AgentLine::new("line-lead", lead, "Claude").line("Leads 2 agents").works(true))
        .child(
            AgentLine::new("line-writer", writer().awake(true), "Writer")
                .line("Edits store.ts")
                .works(true)
                .helper(true),
        )
        .child(
            AgentLine::new("line-asks", face(FaceShape::Ghost, Some(2)).awake(true), "QA writer")
                .line("Waits for your answer")
                .asks(true)
                .helper(true)
                .selected(true),
        )
        .child(AgentLine::new("line-still", writer(), "Writer").line("Finished").time("14:02").helper(true))
}

pub fn talk(fields: &Fields, cx: &App) -> impl IntoElement {
    let writer = || face(FaceShape::Writer, None);
    let act = Button::new("talk-act", "Pause").into_any_element();
    let place = agent_place("talk-place", "Retry the webhooks once", cx);
    let task = TalkCard::new("talk-task", "Task from Claude", "Retry a webhook one time after an error.");
    let asked = TalkCard::new("talk-asked", "Writer to you", "Which status codes try again?");
    div()
        .col()
        .max_w(px(720.))
        .child(agent_head(writer().awake(true), "Writer", agent_about("Works for Claude on", Some(place)), [act], cx))
        .child(talk_line(task.face(face(FaceShape::Lead, None)).at("14:02").framed()))
        .child(talk_line(talk_text("The queue has a retry. I use the same one.", cx)))
        .child(talk_line(talk_tools("talk-tools", "Read 4 files and ran 2 commands", false, |_, _, _| {}, cx)))
        .child(talk_line(asked.face(writer()).at("14:06").asks(true)))
        .child(talk_line(talk_yours("yours", "Only the 5xx ones.", Some("Not read yet"), cx)))
        .child(talk_line(talk_now("Edits store.ts", cx)))
        .child(talk_line(talk_still("Finished at 14:12.", cx)))
        .child(WriteBox::new(&fields.write, "Write to Writer", true))
}

pub fn sheet(fields: &Fields, window: &Window, cx: &App) -> impl IntoElement {
    let name = name_field(&fields.name, "Name of the agent", window, cx);
    let does = detail_field(&fields.does, "What it is for", window, cx).into_any_element();
    let signs = [Icon::Lamp, Icon::Flag, Icon::Eye, Icon::Lock].into_iter().enumerate();
    let choices = [
        choice_line("sheet-model", "Model", "Opus 5.5, from the settings", |_, _, _| {}, cx).into_any_element(),
        choice_line("sheet-known", "Known in", "This workspace", |_, _, _| {}, cx).into_any_element(),
        switch_line("sheet-edit", "Edit files", true, |_, _, _| {}, cx).into_any_element(),
        switch_line("sheet-web", "Use the web", false, |_, _, _| {}, cx).into_any_element(),
    ];
    let chips = [("End to end", true), ("Code only", false)];
    let chips = chips.into_iter().enumerate().map(|(at, (name, on))| ListChip::new(("sheet-chip", at), name, on));
    let copy = Button::new("sheet-copy", "Duplicate").into_any_element();
    let delete = Button::new("sheet-delete", "Delete").quiet().into_any_element();
    div()
        .col()
        .max_w(px(660.))
        .child(sheet_head(sheet_face(face(FaceShape::Ghost, Some(2))), name, Some(does)))
        .child(FacePicker::new(FaceShape::Ghost, Some(2)))
        .child(sheet_title("Its prompt", None, cx))
        .child(prompt_box(&fields.prompt, "Its prompt", window, cx))
        .child(prompt_foot("Only this agent receives it.", "~/.config/app/settings.json", cx))
        .child(sheet_choices(choice_grid(choices)))
        .child(sheet_title("In these lists", None, cx))
        .child(sheet_chips(chips))
        .child(sheet_title("Icon of a step", None, cx))
        .child(div().row().gap(px(12.)).child(step_tile(Icon::Flag, cx)).child(icon_picker(
            signs.map(|(at, glyph)| (glyph, "Icon".into(), at == 1)),
            |_, _, _| {},
            cx,
        )))
        .child(sheet_foot([copy], [delete], cx))
}

pub fn questions(fields: &Fields, window: &Window, cx: &App) -> impl IntoElement {
    let mark = || WorkMark::ticket(Icon::Bug, "nodes");
    let waits = QuestionRow::new("ask-waits", "Which status codes try again?")
        .waits(true)
        .open(true)
        .place(mark(), "Retry the webhooks once")
        .at("3 min")
        .child(choice_list(
            "Which status codes try again?",
            [
                ChoiceRow::new("ask-a", "The 5xx ones", true)
                    .detail("The server can answer later.")
                    .key("1")
                    .advised(true),
                ChoiceRow::new("ask-b", "All of them", false).detail("A wrong address tries again too.").key("2"),
                ChoiceRow::new("ask-c", "The timeouts", false).many(true).key("3"),
            ],
        ))
        .child(answer_box("own-answer", &fields.answer, "Your own answer", window, cx))
        .child(answer_note("Claude goes back to Code, then does 3 steps again.", cx));
    div()
        .col()
        .max_w(px(820.))
        .child(waits)
        .child(
            QuestionRow::new("ask-done", "How many times?")
                .answer("One time", true)
                .place(mark(), "Retry the webhooks once")
                .at("14:02"),
        )
        .child(
            QuestionRow::new("ask-none", "Do we keep the log?")
                .answer("No answer", false)
                .at("Yesterday")
                .selected(true),
        )
}
