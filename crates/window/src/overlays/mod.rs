//! What opens above a page. Each one is a view that closes itself with a `DismissEvent`.

mod ask;
mod deliver;
mod limits;
mod lookup;
mod palette;
mod rule;
mod tray;
mod unsaved;

use crate::{go::Overlay, shell::Shell, words};
pub use ask::AskView;
use protocol::{ThreadId, WorkspaceId};
use ui::prelude::*;

pub struct Opened {
    pub overlay: Overlay,
    pub view: AnyView,
    /// What has the keyboard when the overlay opens.
    pub focus: FocusHandle,
    /// What had the keyboard before.
    pub previous: Option<FocusHandle>,
    _closed: Subscription,
}

/// Where the user is when the overlay opens.
pub struct Scope {
    pub workspace: Option<WorkspaceId>,
    pub thread: Option<ThreadId>,
    /// The window that asks. It keeps its text while it is closed.
    pub ask: Option<Entity<AskView>>,
}

/// `None` if the overlay needs a thread or a workspace and the page has none.
pub fn open(overlay: Overlay, scope: Scope, window: &mut Window, cx: &mut Context<Shell>) -> Option<Opened> {
    let previous = window.focused(cx);
    let (view, focus, closed) = match overlay.clone() {
        Overlay::Ask => {
            let ask = scope.ask?;
            ask.update(cx, AskView::open);
            show(ask, window, cx)
        }
        Overlay::Limits => show(limits::LimitsView::new(cx), window, cx),
        Overlay::Palette(mode) => show(palette::Palette::new(mode, scope, window, cx), window, cx),
        Overlay::Tray => show(tray::Tray::new(scope.thread?, window, cx), window, cx),
        Overlay::Deliver => show(deliver::Deliver::new(scope.thread?, window, cx), window, cx),
        Overlay::Unsaved => show(unsaved::UnsavedView::new(window, cx), window, cx),
        Overlay::Rule(decision) => show(rule::RuleView::new(decision, window, cx), window, cx),
        Overlay::Image(info) => {
            let facts = words::image(&info).map(|facts| facts.join(" · ")).unwrap_or_default();
            show(cx.new(|cx| PictureViewer::new(info.shown.into(), info.size, facts, cx)), window, cx)
        }
    };
    Some(Opened { overlay, view, focus, previous, _closed: closed })
}

fn show<V>(view: Entity<V>, window: &mut Window, cx: &mut Context<Shell>) -> (AnyView, FocusHandle, Subscription)
where
    V: Render + Focusable + EventEmitter<DismissEvent>,
{
    let focus = view.focus_handle(cx);
    focus.focus(window, cx);
    let closed = cx.subscribe_in(&view, window, |shell, _, _: &DismissEvent, window, cx| {
        shell.close_overlay(window, cx);
    });
    (view.into(), focus, closed)
}
