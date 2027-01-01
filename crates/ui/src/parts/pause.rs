//! The button that pauses Claude, and the time that runs beside what Claude does.

use super::{OnClick, tip};
use crate::{
    Layout as _, Tokens as _, motion,
    pixel::{Play, Points},
    size,
};
use gpui_kit::{
    App, ClickEvent, ElementId, SharedString, Task, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};
use std::{rc::Rc, time::Duration};

const PAUSE: (&str, &str) = ("Pause", "Resume");
const PAUSE_ALL: (&str, &str) = ("Pause all", "Resume all");

/// Pauses Claude, or lets it go on. Its glyph and its word change in place, and its width stays, so that a second click
/// takes the first one back.
#[derive(IntoElement)]
pub struct PauseButton {
    id: ElementId,
    paused: bool,
    all: bool,
    tip: Option<SharedString>,
    on_click: Option<OnClick>,
}

impl PauseButton {
    pub fn new(id: impl Into<ElementId>, paused: bool) -> Self {
        Self { id: id.into(), paused, all: false, tip: None, on_click: None }
    }

    /// It pauses all that works, and says it.
    pub fn all(mut self) -> Self {
        self.all = true;
        self
    }

    pub fn tip(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = Some(text.into());
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for PauseButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (pause, resume) = if self.all { PAUSE_ALL } else { PAUSE };
        let word = if self.paused { resume } else { pause };
        // The longer word holds the width for both of them.
        let words = div()
            .relative()
            .child(div().invisible().child(resume))
            .child(div().absolute().top_0().left_0().child(motion::fade(div().child(word), word, cx)));
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(word)
            .tab_index(0)
            .row()
            .flex_none()
            .gap(px(8.))
            .h(px(size::BUTTON_TEXT))
            .px(px(10.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line_strong.opacity(0.))
            .whitespace_nowrap()
            .text_color(c.text_soft)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .active(|s| s.opacity(0.75))
            .focus_visible(move |s| s.border_color(c.text_strong))
            .child(Points::<Play>::new("glyph", self.paused))
            .child(words)
            .when_some(self.tip, |el, text| el.tooltip(tip(text)))
            .when_some(self.on_click, |el, action| {
                el.on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx)
                })
            })
    }
}

/// A time that runs, such as how long Claude works. It wakes its page each second.
#[derive(IntoElement)]
pub struct Clock {
    id: ElementId,
    says: Rc<dyn Fn(&App) -> String>,
    held: bool,
}

struct Tick(Option<Task<()>>);

impl Clock {
    pub fn new(id: impl Into<ElementId>, says: impl Fn(&App) -> String + 'static) -> Self {
        Self { id: id.into(), says: Rc::new(says), held: false }
    }

    /// The time stays as it is.
    pub fn held(mut self, held: bool) -> Self {
        self.held = held;
        self
    }
}

impl RenderOnce for Clock {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let text = SharedString::from((self.says)(cx));
        let tick = window.use_keyed_state(self.id.clone(), cx, |_, _| Tick(None));
        if tick.read(cx).0.is_none() && !self.held {
            tick.update(cx, |tick, cx| {
                let second = cx.background_executor().timer(Duration::from_secs(1));
                tick.0 = Some(cx.spawn(async move |tick, cx| {
                    second.await;
                    let _ = tick.update(cx, |tick, cx| {
                        tick.0 = None;
                        cx.notify();
                    });
                }));
            });
        }
        let clock = div().id(self.id).test_support().aria_label(text.clone());
        clock.flex_none().text_color(cx.colors().text_faint).child(text)
    }
}
