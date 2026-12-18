//! The link between the app and the session that reads its source.

use crate::client::Ask as _;
use protocol::{Command, WorkspaceId};
use std::path::PathBuf;
use ui::prelude::*;

/// The workspace of the session: the one of the link that exists, or the last one that the user opened.
fn workspace(cx: &App) -> Option<WorkspaceId> {
    let replica = cx.replica();
    let linked = replica.settings.maintainer.as_ref().map(|maintainer| maintainer.workspace.clone());
    linked
        .filter(|id| replica.workspaces.contains_key(id))
        .or_else(|| replica.workspaces.values().max_by_key(|known| known.opened_at).map(|known| known.id.clone()))
}

pub fn link(source: PathBuf, cx: &mut App) {
    if let Some(workspace) = workspace(cx) {
        cx.command(Command::LinkMaintainer { workspace, source });
    }
}

/// Asks for the folder of the source, then links it.
pub fn pick_source(cx: &mut App) {
    let path =
        cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = path.await else { return };
        if let Some(source) = paths.into_iter().next() {
            cx.update(|cx| link(source, cx));
        }
    })
    .detach();
}
