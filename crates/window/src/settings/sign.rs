//! The look of a workspace, under its line in the list of the workspaces.

use super::SettingsPage;
use crate::{sign, words};
use protocol::Workspace;
use std::rc::Rc;
use ui::prelude::*;

impl SettingsPage {
    /// The band as the sidebar shows it, then one control for each part of the look.
    pub(super) fn sign_editor(&self, known: &Workspace, cx: &mut Context<Self>) -> Div {
        let look = self.draft.look_of(known);
        let now = sign::of(&Workspace { look: look.clone(), ..known.clone() });
        let (id, this) = (known.id.clone(), cx.weak_entity());
        let change: sign::Change = Rc::new(move |change, cx| {
            let _ = this.update(cx, |this, cx| {
                this.draft.change(&id, change, cx);
                cx.notify();
            });
        });
        let preview = Band::new("look-band", &now).detail(words::count(known.repos.len(), "repo"));
        look_editor(preview, cx).children(sign::controls(&known.id, &look, &now, &change, cx))
    }
}
