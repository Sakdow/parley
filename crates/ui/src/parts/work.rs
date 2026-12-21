//! The work of Claude in a thread: one line for each tool, and the line that folds a run of them.

use super::{OnClick, Waves, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, accesskit::Role, div,
    prelude::*, px,
};
use std::rc::Rc;

const LINE: f32 = 28.;

/// Where a tool is, for the color of its line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineState {
    #[default]
    Done,
    Running,
    Failed,
    Declined,
}

/// One tool on one line: what Claude did, on what, then how it ended.
#[derive(IntoElement)]
pub struct ToolLine {
    id: ElementId,
    glyph: Icon,
    verb: SharedString,
    object: SharedString,
    place: Option<SharedString>,
    end: Vec<AnyElement>,
    state: LineState,
    nested: bool,
    on_click: Option<OnClick>,
}

impl ToolLine {
    pub fn new(id: impl Into<ElementId>, glyph: Icon, verb: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            glyph,
            verb: verb.into(),
            object: SharedString::default(),
            place: None,
            end: Vec::new(),
            state: LineState::Done,
            nested: false,
            on_click: None,
        }
    }

    /// What the tool works on, such as the name of a file.
    pub fn object(mut self, object: impl Into<SharedString>) -> Self {
        self.object = object.into();
        self
    }

    /// Where the object is, such as the folder of a file.
    pub fn place(mut self, place: Option<impl Into<SharedString>>) -> Self {
        self.place = place.map(Into::into).filter(|place: &SharedString| !place.is_empty());
        self
    }

    /// At the end of the line, such as the lines that an edit adds.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }

    pub fn state(mut self, state: LineState) -> Self {
        self.state = state;
        self
    }

    /// A step of a subagent, under its call.
    pub fn nested(mut self, nested: bool) -> Self {
        self.nested = nested;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for ToolLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let tone = match self.state {
            LineState::Failed => c.removed,
            LineState::Declined => c.signal_text,
            LineState::Done | LineState::Running => c.text_faint,
        };
        let mark = match self.state {
            LineState::Running => Waves::new().into_any_element(),
            _ => icon(self.glyph).size(px(size::ICON_SMALL)).text_color(tone).into_any_element(),
        };
        let name = format!("{} {}", self.verb, self.object).trim().to_string();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(name)
            .tab_index(0)
            .row()
            .gap(px(8.))
            .min_h(px(LINE))
            .text_color(c.text_soft)
            .when(self.nested, |el| el.pl(px(16.)))
            .child(div().w(px(size::ICON)).flex().flex_none().justify_center().child(mark))
            .child(div().flex_none().text_color(c.text_faint).child(self.verb))
            .child(div().row().fill().gap(px(6.)).child(div().min_w_0().truncate().child(self.object)).children(
                self.place.map(|place| div().min_w_0().truncate().type_small().text_color(c.text_faint).child(place)),
            ))
            .child(div().row().flex_none().gap(px(6.)).type_small().text_color(tone).children(self.end))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .hover(move |s| s.text_color(c.text))
                    .focus_visible(move |s| s.text_color(c.link))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The line that holds a run of tools. A click shows them under it.
#[derive(IntoElement)]
pub struct WorkHead {
    id: ElementId,
    lead: Option<SharedString>,
    text: SharedString,
    open: bool,
    running: bool,
    on_click: Option<OnClick>,
}

impl WorkHead {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), lead: None, text: text.into(), open: false, running: false, on_click: None }
    }

    /// Before the text, for the whole turn: "Worked for 6m 12s". A rule then ends the line.
    pub fn lead(mut self, lead: Option<impl Into<SharedString>>) -> Self {
        self.lead = lead.map(Into::into);
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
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

impl RenderOnce for WorkHead {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mark = if self.running {
            Waves::new().into_any_element()
        } else {
            let glyph = if self.open { Icon::ChevronDown } else { Icon::ChevronRight };
            icon(glyph).size(px(size::ICON_SMALL)).into_any_element()
        };
        let name = match &self.lead {
            Some(lead) if !self.text.is_empty() => format!("{lead}, {}", self.text),
            Some(lead) => lead.to_string(),
            None => self.text.to_string(),
        };
        let rule = self.lead.is_some();
        let dot = rule && !self.text.is_empty();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(name)
            .aria_expanded(self.open)
            .row()
            .gap(px(8.))
            .min_h(px(LINE))
            .text_color(if self.running { c.text_soft } else { c.text_faint })
            .child(div().w(px(size::ICON)).flex().flex_none().justify_center().child(mark))
            .children(self.lead.map(|lead| div().flex_none().strong().text_color(c.text_soft).child(lead)))
            .when(dot, |el| el.child("·"))
            .child(div().min_w_0().truncate().child(self.text))
            .when(rule, |el| el.child(div().fill().h(px(1.)).ml(px(4.)).bg(c.line)))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .tab_index(0)
                    .hover(move |s| s.text_color(c.text))
                    .focus_visible(move |s| s.text_color(c.link))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}
