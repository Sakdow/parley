//! The swarm in the panel: one card with the agents, their tasks or their posts, and the box that writes to them.

use super::{AgentState, Avatar, Button, Dot, Field, Meter, OnClick, PlanList, PlanMark, Tone, Waves, icon, with_menu};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, Entity, Focusable as _, SharedString, TestSupportExt as _, Window,
    accesskit::Role, component::input::InputState, div, prelude::*, px,
};
use std::rc::Rc;

const HEAD: f32 = 48.;
const EDGE: f32 = 14.;
const AGENT_FACE: f32 = 26.;
const AGENT_LINE: f32 = 60.;
/// The columns on the right of an agent: how far it is, its state, its time.
const PROGRESS: f32 = 84.;
const STATE: f32 = 88.;
const TIME: f32 = 52.;
/// The text of an opened agent starts under its name.
const INDENT: f32 = EDGE + AGENT_FACE + 12.;
/// Holds `59m 59s` on one line.
const STAMP: f32 = 56.;
const TASK_FACE: f32 = 20.;
const BOX: f32 = 36.;

/// The card of the swarm: what its agents do and the switch between its views, then the view.
#[derive(IntoElement)]
pub struct SwarmCard {
    title: SharedString,
    tally: SharedString,
    working: bool,
    switch: Option<AnyElement>,
    rows: Vec<AnyElement>,
}

impl SwarmCard {
    /// `4 agents`, then `2 working, 1 asks you, 1 done`.
    pub fn new(title: impl Into<SharedString>, tally: impl Into<SharedString>) -> Self {
        Self { title: title.into(), tally: tally.into(), working: false, switch: None, rows: Vec::new() }
    }

    pub fn working(mut self, working: bool) -> Self {
        self.working = working;
        self
    }

    /// The choice of the view, at the right of the head.
    pub fn switch(mut self, switch: impl IntoElement) -> Self {
        self.switch = Some(switch.into_any_element());
        self
    }

    /// A row with the margins of the card, such as a post or the filters of the posts.
    pub fn item(mut self, item: impl IntoElement) -> Self {
        self.rows.push(div().px(px(EDGE)).py(px(12.)).child(item).into_any_element());
        self
    }

    /// A row without margins, such as an agent, which has its own.
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    /// A small title between the rows, such as the agents of earlier turns.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        let label = label.into();
        self.rows.push(div().px(px(EDGE)).pt(px(14.)).pb(px(6.)).type_small().child(label).into_any_element());
        self
    }
}

impl RenderOnce for SwarmCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let mark = match self.working {
            true => Waves::new().into_any_element(),
            false => icon(Icon::Team).size(px(size::ICON_SMALL)).text_color(c.text_faint).into_any_element(),
        };
        let head = div()
            .row()
            .gap(px(10.))
            .min_h(px(HEAD))
            .px(px(EDGE))
            .child(div().w(px(size::ICON)).flex().flex_none().justify_center().child(mark))
            .child(div().flex_none().strong().text_color(c.text).child(self.title))
            .child(div().fill().truncate().text_color(c.text_faint).child(self.tally))
            .children(self.switch);
        let rows = self
            .rows
            .into_iter()
            .map(move |row| div().w_full().border_t_1().border_color(c.line).text_color(c.text_faint).child(row));
        div().id("swarm").test_support().card(cx).overflow_hidden().child(head).children(rows)
    }
}

/// One agent of the swarm: its face, its name and kind, what it says now, how far it is, its state and its time. A
/// click opens it in place.
#[derive(IntoElement)]
pub struct AgentRow {
    id: ElementId,
    name: SharedString,
    kind: Option<SharedString>,
    headline: SharedString,
    state: AgentState,
    asks: bool,
    progress: Option<(usize, usize)>,
    meta: SharedString,
    time: SharedString,
    opened: Option<AnyElement>,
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
            asks: false,
            progress: None,
            meta: SharedString::default(),
            time: SharedString::default(),
            opened: None,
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

    /// A question of the agent waits for the user.
    pub fn asks(mut self, asks: bool) -> Self {
        self.asks = asks;
        self
    }

    /// Its tasks: done, then all. Without them, `meta` shows, such as `22 steps`.
    pub fn progress(mut self, progress: Option<(usize, usize)>) -> Self {
        self.progress = progress.filter(|(_, all)| *all > 0);
        self
    }

    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = meta.into();
        self
    }

    /// Since it started, or its whole time once it ends.
    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = time.into();
        self
    }

    /// The agent is open, and this shows under its line.
    pub fn opened(mut self, opened: Option<impl IntoElement>) -> Self {
        self.opened = opened.map(IntoElement::into_any_element);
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
        let small = |icon_name: Icon| icon(icon_name).size(px(size::ICON_SMALL)).into_any_element();
        let (mark, word, tone) = match self.state {
            AgentState::Working if self.asks => (Dot::new(Tone::Signal).into_any_element(), "Asks you", c.signal_text),
            AgentState::Working => (Waves::new().into_any_element(), "Working", c.link),
            AgentState::Done => (small(Icon::Check), "Done", c.added),
            AgentState::Failed => (small(Icon::Warning), "Failed", c.removed),
            AgentState::Stopped => (small(Icon::Stop), "Stopped", c.text_faint),
        };
        let name = div()
            .row()
            .gap(px(8.))
            .child(div().min_w_0().truncate().strong().text_color(c.text).child(self.name.clone()))
            .children(self.kind.map(|kind| div().flex_none().type_small().text_color(c.text_faint).child(kind)));
        let progress = div().col().gap(px(5.)).w(px(PROGRESS)).flex_none().type_small();
        let progress = match self.progress {
            Some((done, all)) => {
                let percent = done as f32 * 100. / all as f32;
                let bar = Meter::new(percent).width(PROGRESS - 12.).tone(Tone::Good);
                progress.text_color(c.text_soft).child(format!("{done} of {all}")).child(bar)
            }
            None => progress.text_color(c.text_faint).child(self.meta),
        };
        let state = div().row().gap(px(6.)).w(px(STATE)).flex_none().type_small().text_color(tone).child(mark);
        let time =
            div().row().justify_end().w(px(TIME)).flex_none().whitespace_nowrap().type_small().text_color(c.text_faint);
        let open = self.opened.is_some();
        let chevron = if open { Icon::ChevronDown } else { Icon::ChevronRight };
        let line = div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("{}, {word}", self.name))
            .tab_index(0)
            .row()
            .gap(px(12.))
            .min_h(px(AGENT_LINE))
            .px(px(EDGE))
            .py(px(8.))
            .child(Avatar::new(self.name).size(AGENT_FACE))
            .child(
                div()
                    .col()
                    .fill()
                    .gap(px(2.))
                    .child(name)
                    .child(div().min_w_0().truncate().type_small().text_color(c.text_soft).child(self.headline)),
            )
            .child(progress)
            .child(state.child(word))
            .child(time.child(self.time))
            .child(icon(chevron).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .when_some(self.on_click, |el, action| {
                el.cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| action(event, window, cx))
            });
        div().col().when(open, |el| el.bg(c.raised)).child(line).children(self.opened)
    }
}

/// What an opened agent did last: a time and a line each, the newest last, then what the user can do with it.
pub fn agent_timeline(
    lines: impl IntoIterator<Item = (SharedString, SharedString)>,
    actions: impl IntoIterator<Item = AnyElement>,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let lines: Vec<_> = lines.into_iter().collect();
    let count = lines.len();
    let stamp = move || div().w(px(STAMP)).flex_none().whitespace_nowrap().type_small().text_color(c.text_faint);
    let rows = lines.into_iter().enumerate().map(move |(at, (time, text))| {
        let newest = at + 1 == count;
        div()
            .row()
            .items_baseline()
            .gap(px(12.))
            .min_h(px(24.))
            .child(stamp().child(time))
            .child(div().fill().text_color(if newest { c.text } else { c.text_soft }).child(text))
    });
    div()
        .col()
        .gap(px(4.))
        .pl(px(INDENT))
        .pr(px(EDGE))
        .pt(px(8.))
        .pb(px(12.))
        .children(rows)
        .child(div().row().gap(px(4.)).pt(px(6.)).ml(px(STAMP + 4.)).children(actions))
}

/// The tasks of one member of the swarm: its face, its name and how many it did, then its list.
#[derive(IntoElement)]
pub struct TaskGroup {
    id: ElementId,
    name: SharedString,
    claude: bool,
    count: SharedString,
    items: Vec<(SharedString, PlanMark)>,
}

impl TaskGroup {
    /// `count` is such as `2 of 5`.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        count: impl Into<SharedString>,
        items: impl IntoIterator<Item = (SharedString, PlanMark)>,
    ) -> Self {
        let (id, name, count) = (id.into(), name.into(), count.into());
        Self { id, name, claude: false, count, items: items.into_iter().collect() }
    }

    /// The tasks of the main conversation, under the mark of Claude.
    pub fn claude(mut self, claude: bool) -> Self {
        self.claude = claude;
        self
    }
}

impl RenderOnce for TaskGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let face = if self.claude { Avatar::claude() } else { Avatar::new(self.name.clone()) }.size(TASK_FACE);
        let head = div()
            .row()
            .gap(px(8.))
            .child(face)
            .child(div().min_w_0().truncate().strong().text_color(c.text).child(self.name))
            .child(div().flex_none().type_small().text_color(c.text_faint).child(self.count));
        let list = div().pl(px(TASK_FACE + 8.)).text_color(c.text).child(PlanList::new(self.id, self.items));
        div().col().gap(px(4.)).child(head).child(list)
    }
}

/// The box where the user writes to the swarm: the member it goes to, then the text. While the user answers a
/// question, the question shows above it.
#[derive(IntoElement)]
pub struct PostBox {
    field: Entity<InputState>,
    to: SharedString,
    on_to: Option<OnClick>,
    menu: Option<AnyElement>,
    answering: Option<SharedString>,
    on_cancel: Option<OnClick>,
}

impl PostBox {
    /// `to` names the member that gets the post, such as `All agents`.
    pub fn new(field: &Entity<InputState>, to: impl Into<SharedString>) -> Self {
        let (field, to) = (field.clone(), to.into());
        Self { field, to, on_to: None, menu: None, answering: None, on_cancel: None }
    }

    /// The button of the member opens the list of the members.
    pub fn on_to(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_to = Some(Rc::new(action));
        self
    }

    /// The list of the members, open above the box: from its button, or from `@` in the text.
    pub fn menu(mut self, menu: Option<impl IntoElement>) -> Self {
        self.menu = menu.map(IntoElement::into_any_element);
        self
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
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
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
        let to = Button::new("post-to", self.to).small().quiet().after(Icon::ChevronDown);
        let to = match self.on_to {
            Some(action) => to.on_click(move |event, window, cx| action(event, window, cx)),
            None => to.disabled(true),
        };
        let focused = self.field.focus_handle(cx).is_focused(window);
        let field = div()
            .id("post-field")
            .test_support()
            .row()
            .gap(px(6.))
            .h(px(BOX))
            .pl(px(4.))
            .pr(px(10.))
            .rounded(px(8.))
            .bg(c.raised)
            .border_1()
            .border_color(if focused { c.text_faint } else { c.line_strong })
            .child(to)
            .child(div().w(px(1.)).h(px(16.)).flex_none().bg(c.line_strong))
            .child(div().fill().child(Field::new(&self.field, "Post to the swarm").bare()));
        div().col().gap(px(6.)).children(answering).child(with_menu(field, self.menu))
    }
}
