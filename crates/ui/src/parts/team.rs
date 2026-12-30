//! The agents that Claude starts: the line of the thread that sums them up, and where each one is.

use super::{AgentFace, OnClick, Waves, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div, prelude::*, px,
};
use std::rc::Rc;

const TEAM_LINE: f32 = 32.;
const FACE: f32 = 18.;
/// More faces than this say nothing more than the count.
const FACES: usize = 5;

/// Where an agent is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Working,
    Done,
    Failed,
    /// The user stopped it.
    Stopped,
}

impl AgentState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Stopped => "Stopped",
        }
    }
}

/// The agents of a turn on one line: how many, what they do, their faces. A click shows the team.
#[derive(IntoElement)]
pub struct TeamRow {
    id: ElementId,
    count: SharedString,
    text: SharedString,
    faces: Vec<AgentFace>,
    running: bool,
    on_click: Option<OnClick>,
}

impl TeamRow {
    pub fn new(id: impl Into<ElementId>, count: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            count: count.into(),
            text: text.into(),
            faces: Vec::new(),
            running: false,
            on_click: None,
        }
    }

    pub fn faces(mut self, faces: impl IntoIterator<Item = AgentFace>) -> Self {
        self.faces = faces.into_iter().collect();
        self
    }

    pub fn running(mut self, running: bool) -> Self {
        self.running = running;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for TeamRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mark = match self.running {
            true => Waves::new().into_any_element(),
            false => icon(Icon::Team).size(px(size::ICON)).text_color(c.text_soft).into_any_element(),
        };
        let faces = self.faces.into_iter().take(FACES).map(|face| face.size(FACE));
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{}, {}", self.count, self.text))
            .tab_index(0)
            .row()
            .gap(px(12.))
            .mx(px(-10.))
            .px(px(10.))
            .min_h(px(TEAM_LINE))
            .rounded(px(size::RADIUS))
            .child(div().w(px(size::ICON)).flex().flex_none().justify_center().child(mark))
            .child(div().flex_none().type_row().text_color(c.text).child(self.count))
            .child(div().fill().truncate().text_color(c.text_faint).child(self.text))
            .child(div().row().flex_none().gap(px(2.)).children(faces))
            .child(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}
