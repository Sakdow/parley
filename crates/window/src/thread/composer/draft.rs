//! The text of the message box stays with its thread, in the engine: from one window to another and after a restart.

use super::Composer;
use crate::{client::Ask as _, words};
use protocol::Command;
use std::time::Duration;
use ui::prelude::*;

/// The engine gets the text when the user stops typing for this time.
const PAUSE: Duration = Duration::from_millis(700);

impl Composer {
    /// The text that the thread kept, in an empty message box.
    pub(super) fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = &self.thread else { return };
        let Some(draft) = cx.replica().threads.get(thread).and_then(|thread| thread.draft.clone()) else { return };
        if !self.input.read(cx).value().is_empty() {
            return;
        }
        self.input.update(cx, |input, cx| input.set_value(draft.text, window, cx));
        self.restored = Some(draft.at);
    }

    /// Waits for a pause of the user, then gives the text to the engine.
    pub(super) fn keep_draft(&mut self, cx: &mut Context<Self>) {
        if self.restored.take().is_some() {
            cx.notify();
        }
        let Some(thread) = self.thread.clone() else { return };
        self.keeping = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                this.keeping = None;
                let text = this.input.read(cx).value().to_string();
                let kept = cx.replica().threads.get(&thread).and_then(|thread| thread.draft.as_ref());
                let kept = kept.map(|draft| draft.text.as_str()).unwrap_or_default();
                if text != kept && !(text.trim().is_empty() && kept.is_empty()) {
                    cx.command(Command::Draft { thread, text });
                }
            });
        }));
    }

    /// Says where the text of the message box comes from, until the user changes it.
    pub(super) fn draft_note(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let at = self.restored?;
        let note = format!("Brouillon gardé · {}", words::ago(cx.now(), at, cx.zone()));
        Some(div().id("draft-note").test_support().type_small().text_color(cx.colors().text_faint).child(note))
    }
}
