//! The agents that Claude starts: the line of the thread that sums them up, and the line of each one in the panel.

use super::{Avatar, Button, Field, OnClick, Waves, icon};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, SharedString, TestSupportExt as _, Window, accesskit::Role,
    component::input::InputState, div, prelude::*, px,
};
use std::rc::Rc;

const TEAM_LINE: f32 = 32.;
const FACE: f32 = 18.;
/// More faces than this say nothing more than the count.
const FACES: usize = 5;
const AGENT_FACE: f32 = 26.;
const AGENT_LINE: f32 = 52.;
const POST_FACE: f32 = 22.;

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
    names: Vec<SharedString>,
    running: bool,
    on_click: Option<OnClick>,
}

impl TeamRow {
    pub fn new(id: impl Into<ElementId>, count: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            count: count.into(),
            text: text.into(),
            names: Vec::new(),
            running: false,
            on_click: None,
        }
    }

    pub fn names(mut self, names: impl IntoIterator<Item = impl Into<SharedString>>) -> Self {
        self.names = names.into_iter().map(Into::into).collect();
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
            false => icon(Icon::Team).size(px(size::ICON_SMALL)).text_color(c.text_faint).into_any_element(),
        };
        let faces = self.names.into_iter().take(FACES).map(|name| Avatar::new(name).size(FACE));
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{}, {}", self.count, self.text))
            .tab_index(0)
            .row()
            .gap(px(8.))
            .min_h(px(TEAM_LINE))
            .text_color(c.text_soft)
            .child(div().w(px(size::ICON)).flex().flex_none().justify_center().child(mark))
            .child(div().flex_none().strong().text_color(c.text).child(self.count))
            .child(div().fill().truncate().text_color(c.text_faint).child(self.text))
            .child(div().row().flex_none().gap(px(2.)).children(faces))
            .child(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .hover(move |s| s.text_color(c.text))
                    .focus_visible(move |s| s.text_color(c.link))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// One agent of the team: its face, its name and kind, what it says now, then where it is. A click opens it.
#[derive(IntoElement)]
pub struct AgentRow {
    id: ElementId,
    name: SharedString,
    kind: Option<SharedString>,
    headline: SharedString,
    state: AgentState,
    meta: SharedString,
    on_click: Option<OnClick>,
}

impl AgentRow {
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, state: AgentState) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            kind: None,
            headline: SharedString::default(),
            state,
            meta: SharedString::default(),
            on_click: None,
        }
    }

    /// The kind of agent, such as Explore.
    pub fn kind(mut self, kind: Option<impl Into<SharedString>>) -> Self {
        self.kind = kind.map(Into::into);
        self
    }

    /// What the agent does now, or what it found.
    pub fn headline(mut self, headline: impl Into<SharedString>) -> Self {
        self.headline = headline.into();
        self
    }

    /// Under the state: its steps and its time.
    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = meta.into();
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for AgentRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (mark, tone) = match self.state {
            AgentState::Working => (Waves::new().into_any_element(), c.text_soft),
            AgentState::Done => (icon(Icon::Check).size(px(size::ICON_SMALL)).into_any_element(), c.text_faint),
            AgentState::Failed => (icon(Icon::Warning).size(px(size::ICON_SMALL)).into_any_element(), c.removed),
            AgentState::Stopped => (icon(Icon::Stop).size(px(size::ICON_SMALL)).into_any_element(), c.text_faint),
        };
        let name = div()
            .row()
            .gap(px(8.))
            .child(div().min_w_0().truncate().strong().text_color(c.text).child(self.name.clone()));
        let name =
            name.children(self.kind.map(|kind| div().flex_none().type_small().text_color(c.text_faint).child(kind)));
        let state = div().row().gap(px(6.)).text_color(tone).child(mark).child(self.state.word());
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{}, {}", self.name, self.state.word()))
            .tab_index(0)
            .row()
            .gap(px(12.))
            .min_h(px(AGENT_LINE))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .child(Avatar::new(self.name).size(AGENT_FACE))
            .child(
                div()
                    .col()
                    .fill()
                    .gap(px(2.))
                    .child(name)
                    .child(div().min_w_0().truncate().type_small().text_color(c.text_soft).child(self.headline)),
            )
            .child(
                div()
                    .col()
                    .flex_none()
                    .items_end()
                    .gap(px(2.))
                    .type_small()
                    .child(state)
                    .child(div().text_color(c.text_faint).child(self.meta)),
            )
            .child(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(c.raised))
                    .focus_visible(move |s| s.bg(c.raised))
                    .on_click(move |event, window, cx| action(event, window, cx))
            })
    }
}

/// The top of the page of one agent: its face, what it found or does now, then its state, steps and time.
#[derive(IntoElement)]
pub struct AgentTitle {
    name: SharedString,
    headline: SharedString,
    meta: SharedString,
}

impl AgentTitle {
    pub fn new(
        name: impl Into<SharedString>,
        headline: impl Into<SharedString>,
        meta: impl Into<SharedString>,
    ) -> Self {
        Self { name: name.into(), headline: headline.into(), meta: meta.into() }
    }
}

impl RenderOnce for AgentTitle {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div().row().items_start().gap(px(12.)).child(Avatar::new(self.name).size(32.)).child(
            div()
                .col()
                .fill()
                .gap(px(2.))
                .child(div().type_title().child(self.headline))
                .child(div().type_small().text_color(c.text_faint).child(self.meta)),
        )
    }
}

/// A text that someone gave, set off by a rule on its left, such as the task of an agent. `fold` cuts it to a height.
pub fn quote(text: impl IntoElement, fold: Option<f32>, cx: &App) -> Div {
    let c = cx.colors();
    div()
        .border_l_2()
        .border_color(c.line_strong)
        .pl(px(12.))
        .text_color(c.text_soft)
        .when_some(fold, |el, height| el.max_h(px(height)).overflow_hidden())
        .child(text)
}

/// A text of an agent among its tools.
pub fn agent_text(text: impl IntoElement, cx: &App) -> Div {
    div().py(px(4.)).text_color(cx.colors().text_soft).child(text)
}

/// A post of the team: who writes to whom, its kind, when, then its text. The answers to a question come under it.
#[derive(IntoElement)]
pub struct PostRow {
    id: ElementId,
    from: SharedString,
    claude: bool,
    to: Option<SharedString>,
    kind: SharedString,
    at: SharedString,
    text: AnyElement,
    asks: bool,
    actions: Vec<AnyElement>,
    answers: Vec<PostRow>,
}

impl PostRow {
    pub fn new(
        id: impl Into<ElementId>,
        from: impl Into<SharedString>,
        kind: impl Into<SharedString>,
        text: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            from: from.into(),
            claude: false,
            to: None,
            kind: kind.into(),
            at: SharedString::default(),
            text: text.into_any_element(),
            asks: false,
            actions: Vec::new(),
            answers: Vec::new(),
        }
    }

    /// The main conversation writes it, so its face is the mark of Claude.
    pub fn claude(mut self, claude: bool) -> Self {
        self.claude = claude;
        self
    }

    pub fn to(mut self, to: Option<impl Into<SharedString>>) -> Self {
        self.to = to.map(Into::into);
        self
    }

    pub fn at(mut self, at: impl Into<SharedString>) -> Self {
        self.at = at.into();
        self
    }

    /// A question that waits for the user. It has the signal.
    pub fn asks(mut self, asks: bool) -> Self {
        self.asks = asks;
        self
    }

    pub fn answers(mut self, answers: Vec<PostRow>) -> Self {
        self.answers = answers;
        self
    }
}

impl ParentElement for PostRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

impl RenderOnce for PostRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let face = if self.claude { Avatar::claude() } else { Avatar::new(self.from.clone()) }.size(POST_FACE);
        let to = self.to.clone().map(|to| {
            div().row().gap(px(6.)).child(div().text_color(c.text_faint).child("to")).child(div().strong().child(to))
        });
        let kind = div()
            .type_small()
            .text_color(if self.asks { c.signal_text } else { c.text_faint })
            .child(self.kind.clone());
        let head = div()
            .row()
            .gap(px(6.))
            .text_color(c.text)
            .child(div().strong().child(self.from.clone()))
            .children(to)
            .child(kind)
            .child(div().fill())
            .child(div().type_small().text_color(c.text_faint).child(self.at));
        let actions = (!self.actions.is_empty()).then(|| div().row().gap(px(6.)).pt(px(4.)).children(self.actions));
        let answers = (!self.answers.is_empty()).then(|| {
            div().col().gap(px(10.)).mt(px(4.)).pl(px(12.)).border_l_2().border_color(c.line).children(self.answers)
        });
        let body = div().col().fill().gap(px(4.)).child(head).child(div().text_color(c.text_soft).child(self.text));
        div()
            .id(self.id)
            .test_support()
            .aria_label(format!("{}, {}", self.from, self.kind))
            .row()
            .items_start()
            .gap(px(10.))
            .when(self.asks, |el| {
                el.p(px(12.)).rounded(px(size::RADIUS_CARD)).border_1().border_color(c.signal).bg(c.raised)
            })
            .child(face)
            .child(body.children(actions).children(answers))
    }
}

/// The posts of the team, one under the other.
pub fn post_feed(posts: impl IntoIterator<Item = PostRow>) -> Div {
    div().col().gap(px(16.)).children(posts)
}

/// The box where the user writes to the team. While the user answers a question, the question shows above it.
#[derive(IntoElement)]
pub struct PostBox {
    field: Entity<InputState>,
    answering: Option<SharedString>,
    on_cancel: Option<OnClick>,
}

impl PostBox {
    pub fn new(field: &Entity<InputState>) -> Self {
        Self { field: field.clone(), answering: None, on_cancel: None }
    }

    /// `Answer to Fix: Stream or map the file?`, with a button that writes a post again.
    pub fn answering(
        mut self,
        question: impl Into<SharedString>,
        on_cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.answering = Some(question.into());
        self.on_cancel = Some(Rc::new(on_cancel));
        self
    }
}

impl RenderOnce for PostBox {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let answering = self.answering.map(|question| {
            let cancel = self.on_cancel.map(|action| {
                Button::new("post-cancel", "Cancel")
                    .small()
                    .quiet()
                    .on_click(move |event, window, cx| action(event, window, cx))
            });
            div()
                .row()
                .gap(px(8.))
                .type_small()
                .text_color(c.text_soft)
                .child(div().fill().truncate().child(question))
                .children(cancel)
        });
        let field =
            div().id("post-field").test_support().child(Field::new(&self.field, "Post to the team").icon(Icon::Team));
        div().col().gap(px(6.)).children(answering).child(field)
    }
}
