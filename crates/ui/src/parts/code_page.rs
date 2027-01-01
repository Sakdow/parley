//! The page of the code: its bar with the open files, the bar of a file, and the rows of the worktrees.

use super::{Button, On, OnClick, Waves, WorkMark, change_size, file_icon, icon, tip};
use crate::{FileIcon, Icon, Layout as _, Tokens as _, Type as _, size};
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, Hsla, SharedString, Stateful, TestSupportExt as _,
    Window, accesskit::Role, div, prelude::*, px, relative,
};
use std::rc::Rc;

const BAR: f32 = 41.;
const FILE_BAR: f32 = 44.;
const FOOT: f32 = 48.;
const SIDE: (f32, f32) = (232., 300.);
const FILE_TAB: (f32, f32) = (112., 220.);
/// The name of a copy gives its place to the open files, down to this width.
const PICK: f32 = 120.;
/// Below this window, a row of a worktree has no place for its size on the disk.
const WIDE: f32 = 1300.;

/// The left part of the page has the same width in the bar and under it.
fn side(cx: &App) -> Div {
    let width = div().flex_none().w(relative(0.21)).min_w(px(SIDE.0)).max_w(px(SIDE.1));
    width.border_r_1().border_color(cx.colors().line)
}

/// The whole page, which has the keyboard.
pub fn code_page(id: impl Into<ElementId>, focus: &FocusHandle) -> Stateful<Div> {
    div().id(id).track_focus(focus).col().size_full()
}

/// The field that finds a file, then the tabs.
pub fn code_bar(field: impl IntoElement, tabs: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_none()
        .h(px(BAR))
        .border_b_1()
        .border_color(cx.colors().line)
        .child(side(cx).row().h_full().pl(px(14.)).pr(px(12.)).child(field))
        .child(div().flex().fill().h_full().pl(px(5.)).child(tabs))
}

/// The tabs of the page, the open files, then the copy of the repository at the right.
pub fn code_tabs(
    tabs: impl IntoIterator<Item = CodeTab>,
    files: Vec<FileTab>,
    end: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    let line = cx.colors().line;
    let files = (!files.is_empty()).then(|| {
        let strip = div().id("open-files").role(Role::TabList).aria_label("Open files");
        strip.flex().min_w_0().flex_shrink_1().ml(px(6.)).border_l_1().border_color(line).children(files)
    });
    div()
        .flex()
        .size_full()
        .child(div().id("code-tabs").role(Role::TabList).flex().flex_none().children(tabs))
        .children(files)
        .child(div().flex_1())
        .child(div().row().flex_shrink(100.).min_w(px(PICK)).px(px(8.)).child(end))
}

/// The list of files at the left, then what the user reads.
pub fn code_frame(left: Option<impl IntoElement>, body: impl IntoElement, cx: &App) -> Div {
    let left = left.map(|left| side(cx).h_full().child(left));
    div().flex().flex_1().min_h_0().children(left).child(div().fill().h_full().child(body))
}

#[derive(IntoElement)]
pub struct CodeTab {
    id: ElementId,
    name: SharedString,
    count: usize,
    on: bool,
    on_click: Option<OnClick>,
}

impl CodeTab {
    /// A count of zero does not show.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, count: usize, on: bool) -> Self {
        Self { id: id.into(), name: name.into(), count, on, on_click: None }
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for CodeTab {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let on = self.on;
        let count = (self.count > 0).then(|| {
            let count = div().font_weight(gpui_kit::FontWeight::NORMAL).text_color(c.text_faint);
            count.child(self.count.to_string())
        });
        div()
            .id(self.id)
            .test_support()
            .role(Role::Tab)
            .aria_label(self.name.clone())
            .aria_selected(on)
            .tab_index(0)
            .relative()
            .row()
            .h_full()
            .gap(px(7.))
            .mx(px(9.))
            .px(px(1.))
            .whitespace_nowrap()
            .cursor_pointer()
            .text_color(if on { c.text_strong } else { c.text_soft })
            .when(on, |el| el.strong())
            .hover(move |s| s.text_color(c.text_strong))
            .focus_visible(move |s| s.text_color(c.link))
            .child(self.name)
            .children(count)
            .when(on, |el| el.child(div().absolute().left_0().right_0().bottom_0().h(px(2.)).bg(c.text_strong)))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// One open file.
#[derive(IntoElement)]
pub struct FileTab {
    id: SharedString,
    icon: FileIcon,
    name: SharedString,
    path: SharedString,
    on: bool,
    unsaved: bool,
    on_click: Option<OnClick>,
    on_close: Option<OnClick>,
}

impl FileTab {
    pub fn new(id: impl Into<SharedString>, path: impl Into<SharedString>, on: bool) -> Self {
        let path: SharedString = path.into();
        let name = path.rsplit('/').next().unwrap_or_default().to_string();
        let icon = FileIcon::of(&path);
        Self { id: id.into(), icon, name: name.into(), path, on, unsaved: false, on_click: None, on_close: None }
    }

    /// Its text is not on the disk. A point takes the place of the cross until the pointer comes.
    pub fn unsaved(mut self, unsaved: bool) -> Self {
        self.unsaved = unsaved;
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }

    pub fn on_close(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for FileTab {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (on, unsaved) = (self.on, self.unsaved);
        let close = self.on_close.map(|action| {
            div()
                .id(SharedString::from(format!("{}-close", self.id)))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Close {}", self.name))
                .flex()
                .items_center()
                .justify_center()
                .size_full()
                .rounded(px(size::RADIUS_SMALL))
                .text_color(c.text_faint)
                .when(!on || unsaved, |el| el.invisible().group_hover("file-tab", |s| s.visible()))
                .hover(move |s| s.bg(c.line_strong).text_color(c.text_strong))
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx);
                })
                .child(icon(Icon::Close).size(px(12.)))
        });
        let point = unsaved.then(|| {
            let point = div().absolute().top(px(7.)).left(px(7.)).size(px(6.)).rounded_full().bg(c.text_soft);
            point.group_hover("file-tab", |s| s.invisible())
        });
        div()
            .id(self.id)
            .test_support()
            .role(Role::Tab)
            .aria_label(self.name.clone())
            .aria_selected(on)
            .tab_index(0)
            .group("file-tab")
            .row()
            .flex_shrink_1()
            .h_full()
            .min_w(px(FILE_TAB.0))
            .max_w(px(FILE_TAB.1))
            .gap(px(7.))
            .pl(px(12.))
            .pr(px(6.))
            .border_r_1()
            .border_color(c.line)
            .cursor_pointer()
            .text_color(if on { c.text_strong } else { c.text_soft })
            .when_else(on, |el| el.bg(c.raised), |el| el.hover(move |s| s.bg(c.hover)))
            .focus_visible(move |s| s.text_color(c.link))
            .tooltip(tip(self.path))
            .child(file_icon(self.icon, false))
            .child(div().fill().truncate().child(self.name))
            .child(div().relative().flex_none().size(px(20.)).children(point).children(close))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The copy of a repository that the page shows, in the hue of the repository. It opens the list of the copies.
#[derive(IntoElement)]
pub struct CopyPick {
    id: ElementId,
    hue: Hsla,
    name: SharedString,
    on_click: Option<OnClick>,
}

impl CopyPick {
    pub fn new(id: impl Into<ElementId>, hue: Hsla, name: impl Into<SharedString>) -> Self {
        Self { id: id.into(), hue, name: name.into(), on_click: None }
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for CopyPick {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(format!("Copy of the repo, {}", self.name))
            .tab_index(0)
            .row()
            .h(px(size::BUTTON_TEXT))
            .min_w_0()
            .max_w(px(320.))
            .gap(px(7.))
            .px(px(9.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .text_color(c.text_strong)
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(icon(Icon::Branch).size(px(size::ICON_SMALL)).text_color(self.hue))
            .child(div().min_w_0().truncate().child(self.name))
            .child(icon(Icon::ChevronDown).size(px(12.)))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The bar over a file or over its change.
pub fn file_bar(cx: &App) -> Div {
    let bar = div().row().flex_none().h(px(FILE_BAR)).pl(px(14.)).pr(px(10.)).gap(px(8.));
    bar.border_b_1().border_color(cx.colors().line)
}

/// The file of a change in its bar, with its folder.
pub fn file_title(path: &str, cx: &App) -> Div {
    let c = cx.colors();
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let mut folder = div().min_w_0().truncate().type_small().text_color(c.text_faint).child(folder.to_string());
    // In a narrow bar, the folder goes before the name does.
    folder.style().flex_shrink = Some(100.);
    let name = div().min_w_0().truncate().text_color(c.text_strong).child(name.to_string());
    div().row().fill().gap(px(8.)).child(file_icon(FileIcon::of(path), false)).child(name).child(folder)
}

/// A few words on a file, in the space that is left. An empty text only takes this space.
pub fn file_say(text: impl Into<SharedString>, cx: &App) -> Div {
    div().fill().truncate().type_small().text_color(cx.colors().text_faint).child(text.into())
}

/// The bar under a file, with the actions that end the work on it at its right.
pub fn file_foot(cx: &App) -> Div {
    let bar = div().row().flex_none().min_h(px(FOOT)).pl(px(10.)).pr(px(12.)).gap(px(6.));
    bar.border_t_1().border_color(cx.colors().line)
}

/// Where a file is: each folder opens the list of what is in it.
#[derive(IntoElement)]
pub struct FilePath {
    path: SharedString,
    on_pick: On<usize>,
}

impl FilePath {
    /// The action receives the place of the folder in the path, from 0.
    pub fn new(path: impl Into<SharedString>, on_pick: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        Self { path: path.into(), on_pick: Rc::new(on_pick) }
    }
}

impl RenderOnce for FilePath {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (folder, name) = self.path.rsplit_once('/').unwrap_or(("", &self.path));
        let name = SharedString::from(name.to_string());
        let parts = folder.split('/').filter(|part| !part.is_empty()).enumerate().map(|(index, part)| {
            let pick = self.on_pick.clone();
            let button = div()
                .id(("path", index))
                .test_support()
                .role(Role::Button)
                .aria_label(part.to_string())
                .tab_index(0)
                .px(px(4.))
                .py(px(2.))
                .rounded(px(4.))
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(c.text_soft)
                .hover(move |s| s.bg(c.hover).text_color(c.text_strong))
                .focus_visible(move |s| s.bg(c.hover))
                .on_click(move |_, window, cx| pick(index, window, cx))
                .child(part.to_string());
            div().row().flex_none().child(button).child(div().text_color(c.text_faint).child("/"))
        });
        let parts: Vec<_> = parts.collect();
        div()
            .row()
            .min_w_0()
            .flex_shrink_1()
            .overflow_hidden()
            .ml(px(-4.))
            .children(parts)
            .child(div().flex_none().px(px(4.)).text_color(c.text_strong).child(name))
    }
}

/// The page of the worktrees: one line that says what they are for, its buttons, then the rows.
pub fn copies_page(
    about: impl Into<SharedString>,
    buttons: impl IntoIterator<Item = impl IntoElement>,
    groups: impl IntoIterator<Item = impl IntoElement>,
    cx: &App,
) -> impl IntoElement {
    let head = div()
        .row()
        .gap(px(6.))
        .min_h(px(size::BUTTON_TEXT))
        .px(px(12.))
        .child(div().fill().type_row().text_color(cx.colors().text_soft).child(about.into()))
        .children(buttons);
    let page = div().max_w(px(size::BOARD)).child(head).children(groups);
    div().id("copies").test_support().size_full().overflow_y_scroll().pt(px(14.)).px(px(12.)).pb(px(60.)).child(page)
}

/// The name of a repository over its copies, after its hue.
pub fn copies_title(name: impl Into<SharedString>, hue: Hsla, cx: &App) -> Div {
    let square = div().flex_none().size(px(8.)).rounded(px(2.)).bg(hue);
    let title = div().strong().text_color(cx.colors().text_strong).child(name.into());
    div().row().gap(px(9.)).px(px(12.)).pt(px(22.)).pb(px(6.)).child(square).child(title)
}

/// One copy of a repository: its branch, who works there, its change and how it stands.
#[derive(IntoElement)]
pub struct CopyRow {
    id: SharedString,
    branch: SharedString,
    used: Option<(WorkMark, SharedString, OnClick)>,
    works: bool,
    idle: SharedString,
    size: Option<(SharedString, u32, u32, OnClick)>,
    state: SharedString,
    disk: SharedString,
    end: Option<AnyElement>,
    on_click: Option<OnClick>,
}

impl CopyRow {
    pub fn new(id: impl Into<SharedString>, branch: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            branch: branch.into(),
            used: None,
            works: false,
            idle: SharedString::default(),
            size: None,
            state: SharedString::default(),
            disk: SharedString::default(),
            end: None,
            on_click: None,
        }
    }

    /// The work of the copy. A click opens it.
    pub fn used(
        mut self,
        mark: WorkMark,
        name: impl Into<SharedString>,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.used = Some((mark, name.into(), Rc::new(action)));
        self
    }

    /// Claude is at work there now.
    pub fn works(mut self, works: bool) -> Self {
        self.works = works;
        self
    }

    /// Why nobody works there.
    pub fn idle(mut self, text: impl Into<SharedString>) -> Self {
        self.idle = text.into();
        self
    }

    /// The change of the copy. A click shows it.
    pub fn change(
        mut self,
        files: impl Into<SharedString>,
        added: u32,
        removed: u32,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.size = Some((files.into(), added, removed, Rc::new(action)));
        self
    }

    /// How the copy stands, then the place that it takes on the disk.
    pub fn state(mut self, state: impl Into<SharedString>, disk: impl Into<SharedString>) -> Self {
        (self.state, self.disk) = (state.into(), disk.into());
        self
    }

    /// The button of its other actions.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }

    pub fn on_click(mut self, action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(action));
        self
    }
}

impl RenderOnce for CopyRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let wide = f32::from(window.viewport_size().width) >= WIDE;
        let link = |id: &str, name: SharedString, action: OnClick| {
            div()
                .id(SharedString::from(format!("{}-{id}", self.id)))
                .test_support()
                .role(Role::Link)
                .aria_label(name)
                .tab_index(0)
                .row()
                .min_w_0()
                .cursor_pointer()
                .focus_visible(move |s| s.text_color(c.link))
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    action(event, window, cx);
                })
        };
        let work = match self.used {
            Some((mark, name, action)) => link("work", name.clone(), action)
                .gap(px(9.))
                .text_color(c.text_soft)
                .hover(move |s| s.text_color(c.text_strong).underline())
                .child(mark.size(20.))
                .child(div().min_w_0().truncate().child(name))
                .when(self.works, |el| el.child(Waves::new().size(14.)))
                .into_any_element(),
            None => div().truncate().text_color(c.text_faint).child(self.idle).into_any_element(),
        };
        let change = self.size.map(|(files, added, removed, action)| {
            let size = change_size(files, added, removed, cx);
            link("changes", "See the change".into(), action).hover(|s| s.underline()).child(size)
        });
        let small = move |text: SharedString| div().type_small().truncate().text_color(c.text_faint).child(text);
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::ListItem)
            .aria_label(self.branch.clone())
            .tab_index(0)
            .row()
            .w_full()
            .h(px(42.))
            .gap(px(16.))
            .px(px(12.))
            .rounded(px(size::RADIUS_FIELD))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(
                div()
                    .flex_none()
                    .w(relative(0.35))
                    .max_w(px(360.))
                    .truncate()
                    .type_code()
                    .type_small()
                    .text_color(c.text_strong)
                    .child(self.branch),
            )
            .child(div().fill().child(work))
            .child(div().flex_none().w(px(150.)).children(change))
            .when(wide, |el| {
                let state = small(self.state).flex_none().w(px(130.));
                el.child(state).child(small(self.disk).flex_none().w(px(58.)).text_right())
            })
            .child(div().flex_none().w(px(size::BUTTON)).children(self.end))
            .when_some(self.on_click, |el, action| el.on_click(move |event, window, cx| action(event, window, cx)))
    }
}

/// The page has no change to show, under the owl: why, the copies that have one, then what the user can do.
pub fn code_calm(
    text: impl Into<SharedString>,
    rows: Vec<ChangedCopy>,
    button: Option<Button>,
    cx: &App,
) -> impl IntoElement {
    let text = text.into();
    let owl = super::note::calm(&text);
    empty_page(Some(owl), text, rows, button, cx)
}

/// The page has nothing to show: why, then what the user can do.
pub fn code_empty(
    text: impl Into<SharedString>,
    rows: Vec<ChangedCopy>,
    button: Option<Button>,
    cx: &App,
) -> impl IntoElement {
    empty_page(None, text.into(), rows, button, cx)
}

fn empty_page(
    owl: Option<Div>,
    text: SharedString,
    rows: Vec<ChangedCopy>,
    button: Option<Button>,
    cx: &App,
) -> impl IntoElement + use<> {
    let rows = (!rows.is_empty()).then(|| div().w_full().max_w(px(560.)).children(rows));
    div()
        .col()
        .items_center()
        .justify_center()
        .size_full()
        .gap(px(12.))
        .px(px(28.))
        .pb(px(60.))
        .children(owl)
        .child(div().type_row().text_color(cx.colors().text_soft).child(text))
        .children(rows)
        .children(button)
}

/// A copy with a change, in the empty page of another copy.
#[derive(IntoElement)]
pub struct ChangedCopy {
    id: ElementId,
    hue: Hsla,
    branch: SharedString,
    size: (SharedString, u32, u32),
    on_click: OnClick,
}

impl ChangedCopy {
    pub fn new(
        id: impl Into<ElementId>,
        hue: Hsla,
        branch: impl Into<SharedString>,
        size: (impl Into<SharedString>, u32, u32),
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let size = (size.0.into(), size.1, size.2);
        Self { id: id.into(), hue, branch: branch.into(), size, on_click: Rc::new(action) }
    }
}

impl RenderOnce for ChangedCopy {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        let (files, added, removed) = self.size;
        div()
            .id(self.id)
            .test_support()
            .role(Role::Button)
            .aria_label(self.branch.clone())
            .tab_index(0)
            .row()
            .w_full()
            .h(px(34.))
            .gap(px(10.))
            .px(px(10.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .child(icon(Icon::Branch).size(px(size::ICON_SMALL)).text_color(self.hue))
            .child(div().fill().truncate().text_color(c.text_strong).child(self.branch))
            .child(change_size(files, added, removed, cx))
            .on_click(move |event, window, cx| (self.on_click)(event, window, cx))
    }
}

/// The title of a group of the search: the files, or one file with the number of its lines.
pub fn found_title(title: impl Into<SharedString>, count: Option<usize>, cx: &App) -> Div {
    let row = div().row().w_full().h(px(size::TREE_ROW)).pt(px(5.)).px(px(8.)).gap(px(8.));
    let row = row.type_small().text_color(cx.colors().text_faint);
    row.child(div().fill().truncate().child(title.into())).children(count.map(|count| count.to_string()))
}

/// A line of a file that has the text of the search.
pub fn found_line(text: impl Into<SharedString>, line: u32, cx: &App) -> Div {
    let c = cx.colors();
    let row = div().row().fill().gap(px(8.)).type_code().type_small();
    let text = div().fill().truncate().text_color(c.text_strong).child(text.into());
    row.child(text).child(div().flex_none().text_color(c.text_faint).child(line.to_string()))
}

/// A function or a type of the search, with its file and its line.
pub fn found_name(name: impl Into<SharedString>, file: impl Into<SharedString>, line: u32, cx: &App) -> Div {
    let c = cx.colors();
    let name = div().min_w_0().truncate().type_code().type_small().text_color(c.text_strong).child(name.into());
    let file = div().fill().truncate().type_small().text_color(c.text_faint).child(file.into());
    div().row().fill().gap(px(8.)).child(name).child(file).child(line_number(line, cx))
}

/// The line of a name, at the end of its row.
pub fn line_number(line: u32, cx: &App) -> Div {
    div().flex_none().type_code().type_small().text_color(cx.colors().text_faint).child(line.to_string())
}

/// The work that a copy of a repository is for, under its changed files. A click opens it.
#[derive(IntoElement)]
pub struct CopyWork {
    id: ElementId,
    mark: WorkMark,
    name: SharedString,
    works: bool,
    on_click: OnClick,
}

impl CopyWork {
    /// `works` says that Claude is at work there now.
    pub fn new(
        id: impl Into<ElementId>,
        mark: WorkMark,
        name: impl Into<SharedString>,
        works: bool,
        action: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self { id: id.into(), mark, name: name.into(), works, on_click: Rc::new(action) }
    }
}

impl RenderOnce for CopyWork {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let c = *cx.colors();
        div()
            .id(self.id)
            .test_support()
            .role(Role::Link)
            .aria_label(self.name.clone())
            .tab_index(0)
            .row()
            .flex_none()
            .h(px(size::BUTTON))
            .gap(px(8.))
            .pl(px(6.))
            .pr(px(8.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .text_color(c.text_soft)
            .hover(move |s| s.bg(c.hover).text_color(c.text_strong))
            .focus_visible(move |s| s.bg(c.hover))
            .child(self.mark.size(20.))
            .child(div().fill().truncate().child(self.name))
            .when(self.works, |el| el.child(Waves::new().size(14.)))
            .on_click(move |event, window, cx| (self.on_click)(event, window, cx))
    }
}
