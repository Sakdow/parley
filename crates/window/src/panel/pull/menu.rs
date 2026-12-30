//! The one open menu of a view, with the keyboard in it while it is open.

use ui::prelude::*;

pub struct OpenMenu<T> {
    what: Option<T>,
    focus: FocusHandle,
    /// What had the keyboard before.
    before: Option<FocusHandle>,
}

impl<T: Clone + PartialEq> OpenMenu<T> {
    pub fn new(cx: &App) -> Self {
        Self { what: None, focus: cx.focus_handle(), before: None }
    }

    pub fn is(&self, what: &T) -> bool {
        self.what.as_ref() == Some(what)
    }

    /// The menu takes the arrows from this handle.
    pub fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn toggle(&mut self, what: T, window: &mut Window, cx: &mut App) {
        if self.is(&what) {
            self.close(window, cx);
            return;
        }
        if self.what.is_none() {
            self.before = window.focused(cx);
        }
        self.what = Some(what);
        self.focus.focus(window, cx);
    }

    /// Tells whether a menu was open. The keyboard goes back to what had it, except if a choice moved it.
    pub fn close(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let was_open = self.what.take().is_some();
        let before = self.before.take();
        if let Some(before) = before.filter(|_| was_open && self.focus.contains_focused(window, cx)) {
            before.focus(window, cx);
        }
        was_open
    }
}
