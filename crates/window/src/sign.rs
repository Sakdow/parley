//! What the windows show of a workspace, so the user knows where they are at a glance.

use crate::client::Ask as _;
use protocol::{Art, Workspace, WorkspaceId};
use ui::prelude::*;

/// What the user chose, and the name gives the rest.
pub fn of(workspace: &Workspace) -> Sign {
    let look = &workspace.look;
    let sign = Sign::of(workspace.name.clone());
    Sign {
        hue: look.hue.map_or(sign.hue, usize::from),
        drawing: look.art.map_or(sign.drawing, drawing),
        emblem: look.emblem,
        ..sign
    }
}

pub fn drawing(art: Art) -> Drawing {
    match art {
        Art::None => Drawing::None,
        Art::Waves => Drawing::Waves,
        Art::Contours => Drawing::Contours,
        Art::Dots => Drawing::Dots,
    }
}

/// The workspace of a window and its sign. A window on no workspace has none.
pub fn here(workspace: Option<&WorkspaceId>, cx: &App) -> Option<(Workspace, Sign)> {
    let workspace = cx.replica().workspaces.get(workspace?)?.clone();
    let sign = of(&workspace);
    Some((workspace, sign))
}
