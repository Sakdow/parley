//! The text of the message box stays with its thread, in the engine: from one window to another and after a restart.
//! The files that go with it stay in this program.

use super::Composer;
use crate::{
    client::{Ask as _, UnsentMessage},
    words,
};
use protocol::{Command, ThreadId};
use std::time::Duration;
use ui::prelude::*;

/// The engine gets the text when the user stops typing for this time.
const PAUSE: Duration = Duration::from_millis(700);

impl Composer {
    /// The text that the thread kept, in an empty message box.
    pub(super) fn restore_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.clone() else { return };
        let draft = cx.replica().threads.get(&thread).and_then(|thread| thread.draft.clone());
        if let Some(draft) = draft.filter(|_| self.input.read(cx).value().is_empty()) {
            write_text(&self.input, draft.text, window, cx);
            self.restored = Some(draft.at);
        }
        self.take_back(window, cx);
    }

    /// What the user wrote for this thread and the engine does not have.
    pub(in crate::thread) fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.clone() else { return };
        let unsent = cx.client().update(cx, |client, _| client.unsent_messages.remove(&(thread, None)));
        let Some(unsent) = unsent else { return };
        for attachment in unsent.attachments {
            self.attach(attachment, cx);
        }
        if !unsent.text.is_empty() && unsent.text != self.text(cx).trim() {
            self.quote(&unsent.text, window, cx);
        }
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
                this.give_draft(thread, cx);
            });
        }));
    }

    pub(super) fn give_draft(&self, thread: ThreadId, cx: &mut App) {
        let text = self.input.read(cx).value().to_string();
        let kept = cx.replica().threads.get(&thread).and_then(|thread| thread.draft.as_ref());
        let kept = kept.map(|draft| draft.text.as_str()).unwrap_or_default();
        if text != kept && !(text.trim().is_empty() && kept.is_empty()) {
            cx.command(Command::Draft { thread, text });
        }
    }

    /// The view goes away. The next one of this thread takes what the user did not send.
    pub(super) fn leave(&mut self, cx: &mut App) {
        let Some(thread) = self.thread.clone().filter(|thread| cx.replica().threads.contains_key(thread)) else {
            return;
        };
        let attachments = std::mem::take(&mut self.attachments);
        if !attachments.is_empty() {
            let unsent = UnsentMessage { attachments, ..UnsentMessage::default() };
            cx.client().update(cx, |client, _| client.unsent_messages.insert((thread.clone(), None), unsent));
        }
        if self.keeping.take().is_some() {
            self.give_draft(thread, cx);
        }
    }

    /// Says where the text of the message box comes from, until the user changes it.
    pub(super) fn draft_note(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let at = self.restored?;
        let note = format!("Draft saved · {}", words::ago(cx.now(), at, cx.zone()));
        Some(div().id("draft-note").test_support().type_small().text_color(cx.colors().text_faint).child(note))
    }
}
