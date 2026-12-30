//! A text that the user edits in place. It goes to the engine when the user stops for a moment.

use gpui_kit::component::input::{InputEvent, TextareaState};
use std::{collections::VecDeque, time::Duration};
use ui::prelude::*;

const PAUSE: Duration = Duration::from_millis(600);
const ROWS: usize = 24;

/// The engine must keep this text.
pub struct Save(pub String);

pub struct LiveText {
    name: &'static str,
    input: Entity<TextareaState>,
    /// The last text that both sides know.
    known: String,
    /// The texts on their way. The engine sends each of them back, and an old one must not undo a new one.
    sent: VecDeque<String>,
    pause: Task<()>,
    _input: Subscription,
}

impl EventEmitter<Save> for LiveText {}

impl LiveText {
    pub fn new(
        name: &'static str,
        text: &str,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, ROWS)
                    .placeholder(placeholder)
                    .default_value(text.to_string())
            });
            Self {
                name,
                _input: cx.subscribe_in(&input, window, |this: &mut Self, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => {
                        cx.notify();
                        this.pause = cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(PAUSE).await;
                            let _ = this.update(cx, |this, cx| this.save(cx));
                        });
                    }
                    InputEvent::Blur => this.save(cx),
                    _ => {}
                }),
                input,
                known: text.to_string(),
                sent: VecDeque::new(),
                pause: Task::ready(()),
            }
        })
    }

    pub fn value(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.take(cx) {
            cx.emit(Save(text));
        }
    }

    /// The user wrote something that the engine does not have yet.
    pub fn is_written(&self, cx: &App) -> bool {
        self.input.read(cx).value() != self.known
    }

    /// The text that the engine does not have yet. The caller sends it.
    pub fn take(&mut self, cx: &mut Context<Self>) -> Option<String> {
        self.pause = Task::ready(());
        let text = self.value(cx);
        if text == self.known {
            return None;
        }
        self.known.clone_from(&text);
        self.sent.push_back(text.clone());
        Some(text)
    }

    /// Shows the text of the engine, except if it is an answer to what the user wrote here. A text that the user still
    /// writes stays, and it leaves after the pause.
    pub fn sync(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.sent.iter().position(|sent| sent == text) {
            self.sent.drain(..=index);
            return;
        }
        if text == self.known {
            return;
        }
        let is_written = self.is_written(cx);
        self.known = text.to_string();
        self.sent.clear();
        if is_written {
            return;
        }
        self.pause = Task::ready(());
        self.input.update(cx, |input, cx| input.set_value(text.to_string(), window, cx));
        cx.notify();
    }
}

impl Focusable for LiveText {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for LiveText {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        field_area(&self.input, self.name)
    }
}
