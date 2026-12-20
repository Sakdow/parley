//! What a turn changed, in a card of the chat: a file, then its blocks of lines.

use super::{On, OnClick, icon};
use crate::{
    Icon, Layout as _, Tokens as _, Type as _,
    code::{self, Line},
    size,
};
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, SharedString, TestSupportExt as _, Window, div, prelude::*, px,
};
use std::rc::Rc;

const FILE_ROW: f32 = 34.;

/// The lines that a file gains and loses, in their colors.
pub fn line_counts(added: u32, removed: u32, cx: &App) -> impl IntoElement + use<> {
    let c = cx.colors();
    div()
        .row()
        .flex_none()
        .gap(px(6.))
        .type_code()
        .when(added > 0, |el| el.child(div().text_color(c.added).child(format!("+{added}"))))
        .when(removed > 0, |el| el.child(div().text_color(c.removed).child(format!("−{removed}"))))
}

/// The line of a changed file. A click opens or closes its blocks.
#[derive(IntoElement)]
pub struct ChangedFile {
    id: ElementId,
    name: SharedString,
    folder: SharedString,
    detail: SharedString,
    added: u32,
    removed: u32,
    open: bool,
    on_click: Option<OnClick>,
}

impl ChangedFile {
    pub fn new(id: impl Into<ElementId>, path: &str, added: u32, removed: u32) -> Self {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        Self {
            id: id.into(),
            name: SharedString::from(name.to_string()),
            folder: SharedString::from(folder.to_string()),
            detail: SharedString::default(),
            added,
            removed,
            open: false,
            on_click: None,
        }
    }

    /// After the folder, for example the count of blocks.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for ChangedFile {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let chevron = if self.open { Icon::ChevronDown } else { Icon::ChevronRight };
        let name = format!("{}, {}", self.name, if self.open { "ouvert" } else { "fermé" });
        div()
            .id(self.id)
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(name)
            .row()
            .gap(px(8.))
            .h(px(FILE_ROW))
            .px(px(12.))
            .border_t_1()
            .border_color(c.line)
            .tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(icon(chevron).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .child(div().flex_none().strong().child(self.name))
            .child(div().min_w_0().truncate().type_small().text_color(c.text_faint).child(self.folder))
            .child(div().fill())
            .when(!self.detail.is_empty(), |el| {
                el.child(div().flex_none().type_small().text_color(c.text_faint).child(self.detail))
            })
            .child(line_counts(self.added, self.removed, cx))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// One block of a changed file: where it is, what the user can do with it, and its lines. A click on a line asks for
/// a remark on it. A long block shows only its place until a click opens it.
#[derive(IntoElement)]
pub struct ChangeBlock {
    id: ElementId,
    around: SharedString,
    place: SharedString,
    action: Option<AnyElement>,
    lines: Vec<Line>,
    folded: Option<(SharedString, OnClick)>,
    taken: Option<SharedString>,
    on_line: Option<On<usize>>,
    under: Vec<(usize, AnyElement)>,
}

impl ChangeBlock {
    /// `around` is the function or the class of the block, and `place` its line.
    pub fn new(id: impl Into<ElementId>, around: impl Into<SharedString>, place: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            around: around.into(),
            place: place.into(),
            action: None,
            lines: Vec::new(),
            folded: None,
            taken: None,
            on_line: None,
            under: Vec::new(),
        }
    }

    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    pub fn lines(mut self, lines: impl IntoIterator<Item = Line>) -> Self {
        self.lines.extend(lines);
        self
    }

    /// The lines stay hidden. `summary` says how many there are, and a click on the place opens them.
    pub fn folded(
        mut self,
        summary: impl Into<SharedString>,
        open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.folded = Some((summary.into(), Rc::new(open)));
        self
    }

    /// The block is out of its file. `text` says so after its place.
    pub fn taken(mut self, text: impl Into<SharedString>) -> Self {
        self.taken = Some(text.into());
        self
    }

    pub fn on_line(mut self, action: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_line = Some(Rc::new(action));
        self
    }

    /// Below a line: a remark, or the field that writes one.
    pub fn under(mut self, line: usize, element: impl IntoElement) -> Self {
        self.under.push((line, element.into_any_element()));
        self
    }
}

impl RenderOnce for ChangeBlock {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let Self { id, around, place, action, lines, folded, taken, on_line, mut under } = self;
        let head = div()
            .row()
            .gap(px(8.))
            .min_h(px(FILE_ROW))
            .pl(px(12.))
            .pr(px(6.))
            .bg(c.raised)
            .when(taken.is_some(), |el| {
                el.child(icon(Icon::Restore).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            })
            .child(
                div()
                    .row()
                    .fill()
                    .min_w_0()
                    .gap(px(8.))
                    .when(!around.is_empty(), |el| {
                        el.child(div().min_w_0().truncate().type_code().text_color(c.text_soft).child(around))
                    })
                    .child(div().flex_none().type_small().text_color(c.text_faint).child(place))
                    .children(folded.as_ref().map(|(summary, _)| {
                        div().flex_none().type_small().text_color(c.text_faint).child(summary.clone())
                    }))
                    .children(taken.map(|text| div().flex_none().type_small().text_color(c.text_soft).child(text))),
            )
            .children(action);
        let head = match &folded {
            Some((_, open)) => {
                let open = open.clone();
                head.id("place")
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .on_click(move |event, window, cx| open(event, window, cx))
                    .into_any_element()
            }
            None => head.into_any_element(),
        };
        let shown = if folded.is_some() { Vec::new() } else { lines };
        under.sort_by_key(|(line, _)| *line);
        let mut under = under.into_iter().peekable();
        let mut rows = Vec::with_capacity(shown.len());
        for (index, line) in shown.into_iter().enumerate() {
            let on_line = on_line.clone();
            rows.push(
                code::wrapped(index, line, cx)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .when_some(on_line, |el, on_line| el.on_click(move |_, window, cx| on_line(index, window, cx)))
                    .test_support()
                    .into_any_element(),
            );
            while let Some((_, element)) = under.next_if(|(line, _)| *line == index) {
                rows.push(div().pl(px(39.)).pr(px(12.)).py(px(6.)).child(element).into_any_element());
            }
        }
        div().id(id).test_support().col().border_t_1().border_color(c.line).child(head).children(rows)
    }
}
