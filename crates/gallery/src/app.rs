//! What the window says of the app itself: its new version and its engine.

use ui::{pixel::FillStep, prelude::*};

fn update(id: &'static str, step: FillStep, words: &'static str, cx: &App) -> Div {
    div().row().gap(px(6.)).child(update_mark(id, step)).child(update_step(words, "Version 2026.12.20.8", cx))
}

pub fn updates(cx: &App) -> impl IntoElement {
    div()
        .row()
        .flex_wrap()
        .gap(px(24.))
        .child(update("update-fills", FillStep::Fills(0.42), "Updating 42%", cx))
        .child(update("update-reads", FillStep::Reads, "Checking", cx))
        .child(update("update-colors", FillStep::Colors, "Installing", cx))
        .child(div().row().gap(px(6.)).child(Mark::new(24.)).child(Button::new("gallery-restart", "Restart").small()))
}

pub fn engine() -> impl IntoElement {
    let log = ["14:17 INFO The engine starts", "14:17 ERROR Another program holds the database"];
    let stopped =
        EngineLine::new(EngineStand::Stopped, "The engine stopped", "Your work is saved. It starts again by itself");
    let back = EngineLine::new(EngineStand::Back, "The engine is back", "Your work is as you left it");
    let down = EngineLine::new(EngineStand::Down, "The engine does not start", "Your work is saved. Nothing runs now")
        .why(Some("Another program holds the database"))
        .log(log)
        .child(Button::new("gallery-again", "Try again").small());
    div().col().w(px(660.)).gap(px(16.)).child(stopped).child(back).child(down)
}
