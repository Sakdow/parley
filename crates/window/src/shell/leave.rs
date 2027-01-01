//! The end of a window and of the app. A text that is not saved goes only if the user says so.

use super::Shell;
use crate::{
    client::Ask as _,
    go::*,
    panel::code::Drafts,
    update::{self, Restart},
};
use ui::prelude::*;

impl Shell {
    /// The other windows keep the app and its drafts. The last one asks.
    pub(super) fn may_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        cx.windows().len() > 1 || self.may_quit(window, cx)
    }

    fn may_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if Drafts::unsaved(cx).is_empty() {
            return true;
        }
        if self.overlay.as_ref().is_none_or(|opened| opened.overlay != Overlay::Unsaved) {
            self.open(&Open(Overlay::Unsaved), window, cx);
        }
        false
    }

    pub(super) fn close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            window.remove_window();
        }
    }

    pub(super) fn quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_quit(window, cx) {
            leave(cx);
        }
    }

    pub(super) fn restart(&mut self, restart: &Restart, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_quit(window, cx) {
            return;
        }
        if !restart.now && cx.replica().is_working() {
            return update::entity(cx).update(cx, |update, cx| update.wait_for_claude(cx));
        }
        update::restart(restart.now, cx);
    }
}

/// The app quits with its last window.
pub fn leave(cx: &mut App) {
    cx.defer(|cx| {
        for window in cx.windows() {
            let _ = window.update(cx, |_, window, _| window.remove_window());
        }
    });
}
