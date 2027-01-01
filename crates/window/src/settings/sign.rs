//! The look of a workspace, among the rows of its page.

use super::{SettingsPage, row::Line};
use crate::sign;
use protocol::Workspace;
use ui::prelude::*;

impl SettingsPage {
    /// One row for each part of the look. The picked banner shows the change at once.
    pub(super) fn look_lines(&self, known: &Workspace, cx: &mut Context<Self>) -> Vec<Line> {
        let look = self.draft.look_of(known);
        let now = sign::of(&Workspace { look: look.clone(), ..known.clone() });
        let (id, this) = (known.id.clone(), cx.weak_entity());
        let change = sign::Change::new(move |edit, send, cx| {
            let _ = this.update(cx, |this, cx| {
                this.draft.change(&id, edit, send, cx);
                cx.notify();
            });
        });
        sign::lines(&known.id, &look, &now, &change, cx)
    }
}
