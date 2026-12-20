//! The parts of a thread: what Claude does now, what waits, and what a turn changed.

use super::{Dot, Tag, Tone, Waves, icon, key_hint};
use crate::{Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{AnyElement, App, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px};

const STRIP: f32 = 36.;
const QUEUED_ROW: f32 = 40.;
const PLAN_ROW: f32 = 28.;
/// The column of the mark of a plan item, as wide as the waves.
const PLAN_MARK: f32 = 16.;

/// A card in the thread. Its buttons are right under what they act on.
#[derive(IntoElement)]
pub struct StepCard {
    id: ElementId,
    glyph: Icon,
    tone: Tone,
    title: SharedString,
    detail: Option<SharedString>,
    end: Option<AnyElement>,
    rows: Vec<AnyElement>,
    body: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    note: Option<SharedString>,
}

impl StepCard {
    pub fn new(id: impl Into<ElementId>, glyph: Icon, tone: Tone, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            glyph,
            tone,
            title: title.into(),
            detail: None,
            end: None,
            rows: Vec::new(),
            body: Vec::new(),
            actions: Vec::new(),
            note: None,
        }
    }

    /// Lines from one edge to the other, under the title: a list of files, the lines of a diff.
    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.rows.extend(rows.into_iter().map(IntoElement::into_any_element));
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// At the right of the title, for a count or a size.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }

    pub fn body(mut self, body: impl IntoElement) -> Self {
        self.body.push(body.into_any_element());
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.actions.extend(actions.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// A sentence after the buttons, about what they do.
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }
}

impl RenderOnce for StepCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let head = div()
            .row()
            .items_start()
            .gap(px(8.))
            .px(px(12.))
            .py(px(10.))
            .child(icon(self.glyph).mt(px(2.)).text_color(self.tone.color(cx)))
            .child(
                div()
                    .col()
                    .fill()
                    .gap(px(2.))
                    .child(div().strong().child(self.title))
                    .children(self.detail.map(|detail| div().type_small().text_color(c.text_soft).child(detail))),
            )
            .children(self.end.map(|end| div().type_small().text_color(c.text_faint).child(end)));
        let footer = (!self.actions.is_empty() || self.note.is_some()).then(|| {
            div()
                .col()
                .gap(px(6.))
                .px(px(10.))
                .py(px(8.))
                .border_t_1()
                .border_color(c.line)
                .when(!self.actions.is_empty(), |el| {
                    el.child(div().row().flex_wrap().gap(px(6.)).children(self.actions))
                })
                .children(self.note.map(|note| div().px(px(2.)).type_small().text_color(c.text_faint).child(note)))
        });
        div()
            .id(self.id)
            .test_support()
            .card(cx)
            .bg(c.pane)
            .child(head)
            .when(!self.rows.is_empty(), |el| el.child(div().col().overflow_hidden().children(self.rows)))
            .when(!self.body.is_empty(), |el| {
                el.child(div().col().gap(px(8.)).px(px(12.)).pb(px(10.)).children(self.body))
            })
            .children(footer)
    }
}

/// A line of a card about a job that runs elsewhere, such as a check of the forge: its sign, its name, what it says and
/// its state. The text of a failure keeps its lines, in the letters of code.
#[derive(IntoElement)]
pub struct StatusLine {
    id: ElementId,
    sign: AnyElement,
    name: SharedString,
    detail: SharedString,
    state: Option<(SharedString, Tone)>,
    failed: bool,
}

impl StatusLine {
    pub fn new(id: impl Into<ElementId>, sign: impl IntoElement, name: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            sign: sign.into_any_element(),
            name: name.into(),
            detail: SharedString::default(),
            state: None,
            failed: false,
        }
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    /// A tag at the end of the line.
    pub fn state(mut self, state: impl Into<SharedString>, tone: Tone) -> Self {
        self.state = Some((state.into(), tone));
        self
    }

    pub fn failed(mut self, failed: bool) -> Self {
        self.failed = failed;
        self
    }
}

impl RenderOnce for StatusLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let label =
            [Some(self.name.clone()), self.state.as_ref().map(|(state, _)| state.clone()), Some(self.detail.clone())];
        let label: Vec<SharedString> = label.into_iter().flatten().filter(|part| !part.is_empty()).collect();
        let detail = match self.failed {
            true => div().type_code().line_clamp(4).text_color(c.text_soft),
            false => div().type_small().truncate().text_color(c.text_faint),
        };
        div()
            .id(self.id)
            .test_support()
            .aria_label(label.join(", "))
            .row()
            .items_start()
            .gap(px(10.))
            .px(px(12.))
            .py(px(6.))
            .border_t_1()
            .border_color(c.line)
            .child(div().w(px(size::ICON)).h(px(20.)).flex_none().row().justify_center().child(self.sign))
            .child(
                div()
                    .col()
                    .fill()
                    .min_w_0()
                    .child(div().truncate().child(self.name))
                    .when(!self.detail.is_empty(), |el| el.child(detail.child(self.detail))),
            )
            .children(self.state.map(|(state, tone)| Tag::new(state).tone(tone)))
    }
}

/// What Claude does now, between the thread and the message box, with the time of the step and of the turn.
#[derive(IntoElement)]
pub struct LiveStrip {
    id: ElementId,
    doing: SharedString,
    target: Option<SharedString>,
    since: Option<SharedString>,
    turn: Option<SharedString>,
    end: Option<AnyElement>,
}

impl LiveStrip {
    pub fn new(id: impl Into<ElementId>, doing: impl Into<SharedString>) -> Self {
        Self { id: id.into(), doing: doing.into(), target: None, since: None, turn: None, end: None }
    }

    /// The file, the command or the pattern of the step.
    pub fn target(mut self, target: impl Into<SharedString>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// Since when the step runs.
    pub fn since(mut self, since: impl Into<SharedString>) -> Self {
        self.since = Some(since.into());
        self
    }

    /// How long the whole turn has run. A clock marks it.
    pub fn turn(mut self, turn: impl Into<SharedString>) -> Self {
        self.turn = Some(turn.into());
        self
    }

    /// At the right end, such as the button that opens the plan.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }
}

impl RenderOnce for LiveStrip {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        // In a narrow thread the times shrink first. What Claude does and the end button stay whole.
        let faint = |text: SharedString| div().min_w_0().truncate().type_small().text_color(c.text_faint).child(text);
        div()
            .id(self.id)
            .test_support()
            .row()
            .gap(px(8.))
            .h(px(STRIP))
            .pl(px(12.))
            .pr(px(6.))
            .mb(px(8.))
            .rounded(px(size::RADIUS_CARD))
            .border_1()
            .border_color(c.line)
            .bg(c.pane)
            .child(Waves::new())
            .child(div().flex_none().child(self.doing))
            .children(
                self.target.map(|target| div().min_w_0().truncate().type_code().text_color(c.text_soft).child(target)),
            )
            .children(self.since.map(faint))
            .child(div().fill())
            .children(self.turn.map(|turn| {
                let clock = icon(Icon::Clock).flex_none().size(px(size::ICON_SMALL)).text_color(c.text_faint);
                div().row().min_w_0().gap(px(4.)).child(clock).child(faint(turn))
            }))
            .children(self.end.map(|end| div().flex_none().child(end)))
    }
}

/// Where an item of a plan is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanMark {
    Todo,
    Doing,
    Done,
}

/// The steps of a plan, numbered, with the one that runs.
#[derive(IntoElement)]
pub struct PlanList {
    id: ElementId,
    items: Vec<(SharedString, PlanMark)>,
}

impl PlanList {
    pub fn new(id: impl Into<ElementId>, items: impl IntoIterator<Item = (SharedString, PlanMark)>) -> Self {
        Self { id: id.into(), items: items.into_iter().collect() }
    }
}

impl RenderOnce for PlanList {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let rows = self.items.into_iter().enumerate().map(|(at, (text, mark))| {
            let glyph = match mark {
                PlanMark::Done => icon(Icon::Check).size(px(size::ICON_SMALL)).text_color(c.added).into_any_element(),
                PlanMark::Doing => Waves::new().into_any_element(),
                PlanMark::Todo => Dot::new(Tone::Faint).hollow().into_any_element(),
            };
            let color = match mark {
                PlanMark::Done => c.text_faint,
                PlanMark::Doing => c.text,
                PlanMark::Todo => c.text_soft,
            };
            div()
                .row()
                .gap(px(10.))
                .min_h(px(PLAN_ROW))
                .child(div().w(px(PLAN_MARK)).flex_none().row().justify_center().child(glyph))
                .child(div().fill().text_color(color).child(text))
                .child(div().flex_none().type_small().text_color(c.text_faint).child((at + 1).to_string()))
        });
        div().id(self.id).test_support().col().children(rows)
    }
}

/// A message that waits for the end of the turn, on one line. The dashed edge says that it has not left. In
/// the editor, the edge is solid, the key that saves goes up right and the actions go below the text.
#[derive(IntoElement)]
pub struct QueuedMessage {
    id: ElementId,
    lead: SharedString,
    text: SharedString,
    editor: Option<AnyElement>,
    hint: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl QueuedMessage {
    /// `lead` says when it leaves, such as « Puis : ».
    pub fn new(id: impl Into<ElementId>, lead: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
        Self { id: id.into(), lead: lead.into(), text: text.into(), editor: None, hint: None, actions: Vec::new() }
    }

    /// The text area in place of the text. `lead` becomes the caption above it.
    pub fn editor(mut self, editor: impl IntoElement) -> Self {
        self.editor = Some(editor.into_any_element());
        self
    }

    /// The key that saves, at the left of the actions of the editor.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn actions(mut self, actions: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.actions.extend(actions.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl RenderOnce for QueuedMessage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let frame = div()
            .id(self.id)
            .test_support()
            .rounded(px(size::RADIUS_CARD))
            .border_1()
            .border_color(c.line_strong)
            .text_color(c.text_soft);
        let clock = icon(Icon::Clock).size(px(size::ICON_SMALL)).text_color(c.text_faint).flex_none();
        let lead = div().flex_none().type_small().text_color(c.text_faint).child(self.lead);
        let Some(editor) = self.editor else {
            let text = div().fill().min_w_0().truncate().type_small().text_color(c.text).child(self.text);
            return frame
                .border_dashed()
                .row()
                .gap(px(8.))
                .h(px(QUEUED_ROW))
                .pl(px(12.))
                .pr(px(6.))
                .child(clock)
                .child(lead)
                .child(text)
                .child(div().row().flex_none().children(self.actions));
        };
        frame
            .bg(c.pane)
            .col()
            .gap(px(8.))
            .px(px(12.))
            .py(px(10.))
            .child(
                div()
                    .row()
                    .gap(px(6.))
                    .child(clock)
                    .child(lead)
                    .child(div().fill())
                    .children(self.hint.map(|hint| key_hint(hint, cx))),
            )
            .child(div().text_color(c.text).child(editor))
            .child(div().row().flex_wrap().justify_end().gap(px(6.)).children(self.actions))
    }
}
