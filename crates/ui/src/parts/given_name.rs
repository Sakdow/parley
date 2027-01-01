//! The name of a conversation. The one that Claude gives comes in from the left, in each place that shows it.

use crate::pixel::{Cover, cover};
use gpui_kit::{App, ElementId, Hsla, SharedString, Window, div, prelude::*};
use std::time::Instant;

/// How long a name takes to come, in seconds.
const COMES: f32 = 0.42;

#[derive(IntoElement)]
pub struct GivenName {
    id: SharedString,
    name: SharedString,
    by_claude: bool,
    over: Hsla,
}

struct Known {
    name: SharedString,
    changes: usize,
    since: Option<Instant>,
}

impl GivenName {
    /// `over` is the color behind the name.
    pub fn new(id: impl Into<SharedString>, name: impl Into<SharedString>, over: Hsla) -> Self {
        Self { id: id.into(), name: name.into(), by_claude: false, over }
    }

    /// The user did not choose the name, so a new one comes from Claude.
    pub fn by_claude(mut self, by_claude: bool) -> Self {
        self.by_claude = by_claude;
        self
    }
}

impl RenderOnce for GivenName {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = cx.background_executor().now();
        let first = Known { name: self.name.clone(), changes: 0, since: None };
        let known = window.use_keyed_state(ElementId::Name(self.id.clone()), cx, |_, _| first);
        if known.read(cx).name != self.name {
            let since = self.by_claude.then_some(now);
            known.update(cx, |known, _| {
                (known.name, known.changes, known.since) = (self.name.clone(), known.changes + 1, since);
            });
        }
        let (changes, since) = (known.read(cx).changes, known.read(cx).since);
        let comes = since.is_some_and(|since| now.duration_since(since).as_secs_f32() < COMES * 1.5);
        let veil = comes.then(|| cover((self.id, changes), Cover::Shows, COMES, self.over, window, cx)).flatten();
        // The veil is as wide as the name, so the letters take the whole time.
        div().flex().min_w_0().child(div().relative().min_w_0().truncate().child(self.name).children(veil))
    }
}
