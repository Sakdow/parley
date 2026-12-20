//! In an empty message box, a key gives back the last message of the user, to change it and send it again.

use super::Composer;
use crate::client::Ask as _;
use protocol::Origin;
use ui::prelude::*;

actions!(composer, [RecallMessage]);

impl Composer {
    /// With a text in the box, the key goes on to the text field, which moves the cursor.
    pub(super) fn recall(&mut self, _: &RecallMessage, window: &mut Window, cx: &mut Context<Self>) {
        let turns =
            self.thread.as_ref().and_then(|thread| cx.replica().open.get(thread)).map(|open| open.turns.values());
        let mine = turns.into_iter().flatten().filter(|turn| matches!(turn.origin, Origin::You));
        let last = mine.max_by_key(|turn| turn.index).map(|turn| turn.text.clone());
        let Some(text) = last.filter(|_| self.input.read(cx).value().is_empty()) else { return cx.propagate() };
        self.input.update(cx, |input, cx| {
            input.set_value(text.clone(), window, cx);
            input.set_selections(vec![(text.len()..text.len(), false)], cx);
        });
        self.keep_draft(cx);
    }
}
