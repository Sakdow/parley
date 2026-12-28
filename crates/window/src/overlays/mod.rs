//! What opens above a page. Each one is a view that closes itself with a `DismissEvent`.

mod deliver;
mod launch;
mod limits;
mod lookup;
mod palette;
mod rule;
mod tray;
mod unsaved;

use crate::{go::Overlay, shell::Shell, words};
use protocol::{ThreadId, WorkspaceId};
use ui::prelude::*;

pub struct Opened {
    pub overlay: Overlay,
    pub view: AnyView,
    /// What had the keyboard before.
    pub previous: Option<FocusHandle>,
    _closed: Subscription,
}

/// Where the user is when the overlay opens.
pub struct Scope {
    pub workspace: Option<WorkspaceId>,
    pub thread: Option<ThreadId>,
}

/// `None` if the overlay needs a thread and the page has none.
pub fn open(overlay: Overlay, scope: Scope, window: &mut Window, cx: &mut Context<Shell>) -> Option<Opened> {
    let previous = window.focused(cx);
    let (view, closed) = match overlay.clone() {
        Overlay::Limits => show(limits::LimitsView::new(scope.thread, cx), window, cx),
        Overlay::Palette(mode) => show(palette::Palette::new(mode, scope, window, cx), window, cx),
        Overlay::Tray => show(tray::Tray::new(scope.thread?, window, cx), window, cx),
        Overlay::Launch(pull) => show(launch::Launch::new(pull, scope.workspace?, window, cx), window, cx),
        Overlay::Deliver => show(deliver::Deliver::new(scope.thread?, window, cx), window, cx),
        Overlay::Unsaved => show(unsaved::UnsavedView::new(window, cx), window, cx),
        Overlay::Rule(decision) => show(rule::RuleView::new(decision, window, cx), window, cx),
        Overlay::Image(info) => {
            let facts = words::image(&info).map(|facts| facts.join(" · ")).unwrap_or_default();
            show(cx.new(|cx| PictureViewer::new(info.shown.into(), info.size, facts, cx)), window, cx)
        }
    };
    Some(Opened { overlay, view, previous, _closed: closed })
}

fn show<V>(view: Entity<V>, window: &mut Window, cx: &mut Context<Shell>) -> (AnyView, Subscription)
where
    V: Render + Focusable + EventEmitter<DismissEvent>,
{
    view.focus_handle(cx).focus(window, cx);
    let closed = cx.subscribe_in(&view, window, |shell, _, _: &DismissEvent, window, cx| {
        shell.close_overlay(window, cx);
    });
    (view.into(), closed)
}
