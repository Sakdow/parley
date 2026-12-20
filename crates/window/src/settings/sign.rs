//! The look of a workspace: its hue, its drawing, its emblem and the line along the top of its windows.

use super::{SettingsPage, row::choice};
use crate::{client::Ask as _, sign, words};
use protocol::{Art, Command, Workspace, WorkspaceId, WorkspaceLook};
use ui::prelude::*;

const ARTS: [(Art, &str); 4] =
    [(Art::None, "None"), (Art::Waves, "Waves"), (Art::Contours, "Contours"), (Art::Dots, "Dots")];

impl SettingsPage {
    /// What the user chose last, before the engine confirms it. A second change starts from it.
    fn look_of(&self, workspace: &Workspace) -> WorkspaceLook {
        match &self.wanted_look {
            Some((id, look)) if *id == workspace.id => look.clone(),
            _ => workspace.look.clone(),
        }
    }

    fn restyle(&mut self, workspace: &WorkspaceId, change: impl FnOnce(&mut WorkspaceLook), cx: &mut Context<Self>) {
        let Some(known) = cx.replica().workspaces.get(workspace).cloned() else { return };
        let mut look = self.look_of(&known);
        change(&mut look);
        cx.command(Command::SetWorkspaceLook { workspace: workspace.clone(), look: look.clone() });
        self.wanted_look = Some((workspace.clone(), look));
        cx.notify();
    }

    /// The engine confirmed the look that the user wanted, or refused it.
    pub(super) fn settle_look(&mut self, refused: bool, cx: &App) {
        let confirmed = |(id, look): &(WorkspaceId, WorkspaceLook)| {
            cx.replica().workspaces.get(id).is_none_or(|known| known.look == *look)
        };
        if refused || self.wanted_look.as_ref().is_some_and(confirmed) {
            self.wanted_look = None;
        }
    }

    /// The band as the sidebar shows it, then one control for each part of the look.
    pub(super) fn sign_editor(&self, known: &Workspace, cx: &mut Context<Self>) -> Div {
        let look = self.look_of(known);
        let now = sign::of(&Workspace { look: look.clone(), ..known.clone() });
        let id = known.id.clone();
        let this = cx.weak_entity();
        let change = move |change: Box<dyn FnOnce(&mut WorkspaceLook)>, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.restyle(&id, change, cx));
        };
        let click = |action: fn(&mut WorkspaceLook)| {
            let change = change.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| change(Box::new(action), cx)
        };
        let hue = HuePicker::new("look-hue", look.hue.map(usize::from)).on_pick({
            let change = change.clone();
            move |hue, _, cx| {
                let hue = hue.and_then(|hue| u8::try_from(hue).ok());
                change(Box::new(move |look| look.hue = hue), cx);
            }
        });
        let shown = ARTS.iter().map(|(art, _)| *art).find(|art| sign::drawing(*art) == now.drawing);
        let art = choice("look-art", &ARTS, shown.unwrap_or(Art::None), {
            let change = change.clone();
            move |art, _, cx| change(Box::new(move |look| look.art = Some(art)), cx)
        });
        let shuffle = Button::new("look-shuffle", "Shuffle")
            .small()
            .before(Icon::Shuffle)
            .on_click(click(|look| look.emblem = look.emblem.wrapping_add(1)));
        let reset = Button::new("look-reset", "Reset")
            .small()
            .quiet()
            .disabled(look.emblem == 0)
            .on_click(click(|look| look.emblem = 0));
        let top_line = Switch::new("look-top-line", "Top line", look.top_line)
            .on_toggle(move |on, _, cx| change(Box::new(move |look| look.top_line = on), cx));
        let preview = Band::new("look-band", &now).detail(words::count(known.repos.len(), "repo"));
        look_editor(preview, cx)
            .child(label_line("Color", [hue], cx))
            .child(label_line("Art", [art], cx))
            .child(label_line("Emblem", [shuffle, reset], cx))
            .child(label_line("Top line", [top_line], cx))
    }
}
