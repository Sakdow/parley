//! The parts of a conversation: the pause, the phone of Remote Control, what a tool got and gave back, the summary.

use ui::{
    pixel::{Link, Phone, Points},
    prelude::*,
};

pub fn pause() -> impl IntoElement {
    let one = |id: &'static str, clock: &'static str, paused: bool| {
        let time = Clock::new(clock, |_| "2 min".into()).held(true);
        div().row().gap(px(10.)).child(time).child(PauseButton::new(id, paused).on_click(|_, _, _| {}))
    };
    div().row().gap(px(40.)).child(one("works", "works-clock", false)).child(one("paused", "paused-clock", true))
}

pub fn foot(cx: &App) -> impl IntoElement {
    let phone = |id: &'static str, link, words: &'static str| {
        foot_item(id, cx).child(Points::<Phone>::new(id, link)).child(words).into_any_element()
    };
    foot_line().children([
        phone("phone-off", Link::Off, "Remote"),
        phone("phone-connecting", Link::Connecting, "Connecting"),
        phone("phone-on", Link::On, "Remote on"),
    ])
}

pub fn tool(cx: &App) -> impl IntoElement {
    let text = |text: &'static str| div().px(px(12.)).type_code().text_color(cx.colors().text_soft).child(text);
    let copy = |id: &'static str| CopyButton::new(id, "npm test", "Copy").into_any_element();
    ToolBlock::new(
        "gallery-tool",
        vec![
            ToolPart::new("Input", text("npm test -- export")).actions([copy("copy-input")]),
            ToolPart::new("Output", text("9 tests pass in 1.2 s")).actions([copy("copy-output")]),
        ],
    )
}

pub fn summary() -> impl IntoElement {
    SummaryCard::new("gallery-summary", "24 messages in a summary")
        .said("You asked", "The export loses its last line when the file ends without a new line.")
        .said("Claude", "The reader stops at the last break. The correction reads the rest, and a test covers it.")
        .action(Button::new("gallery-messages", "Show the messages").quiet().small())
}
