use super::{DiffEvent, DiffView, HEAD, Row, file::File, rows};
use crate::words;
use gpui_kit::{accesskit::Role, component::scroll::Scrollbar};
use protocol::{DiffSide, FileStatus};
use ui::{code, prelude::*};

impl DiffView {
    pub(super) fn view(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.row(index, window, cx));
        div()
            .id("diff")
            .test_support()
            .role(Role::List)
            .aria_label("Diff")
            .track_focus(&self.focus)
            .tab_index(0)
            .on_key_down(cx.listener(Self::key_down))
            .relative()
            .size_full()
            .overflow_hidden()
            .child(list(self.list.clone(), item).size_full())
            .children(self.sticky(cx))
            .child(div().absolute().top_0().bottom_0().right_0().w(px(12.)).child(Scrollbar::vertical(&self.list)))
    }

    /// The head of the file stays at the top while its lines scroll.
    fn sticky(&self, cx: &mut Context<Self>) -> Option<Div> {
        let file = self.top.filter(|_| self.short.is_none())?;
        let head = *self.heads.get(file as usize)?;
        let top = self.list.logical_scroll_top();
        if head == top.item_ix && top.offset_in_item <= px(0.) {
            return None;
        }
        let next = self.heads.get(file as usize + 1).and_then(|next| self.list.bounds_for_item(*next));
        let room = next.map_or(HEAD, |next| f32::from(next.top() - self.list.viewport_bounds().top()));
        let up = (room - HEAD).min(0.);
        Some(div().absolute().top(px(up)).left_0().right_0().child(self.head(file, "sticky", cx)))
    }

    fn row(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = self.rows.get(index).copied() else { return div().into_any_element() };
        div().w_full().child(self.content(index, row, window, cx)).into_any_element()
    }

    fn content(&mut self, index: usize, row: Row, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match row {
            Row::File(file) => {
                let line = cx.colors().line;
                div()
                    .when(file > 0, |el| el.border_t_1().border_color(line))
                    .child(self.head(file, "file", cx))
                    .into_any_element()
            }
            Row::Gap { file, block } => self.gap(index, file, block, cx),
            Row::Block { file, block } => self.block_head(file, block, cx),
            Row::Line { file, block, line } => self.line(index, (file, block, line), window, cx),
            Row::Note(name) => {
                let key = self.key(name);
                let on_line = index > 0 && matches!(self.rows[index - 1], Row::Line { .. } | Row::Note(_));
                let draw = self.draw.clone();
                div()
                    .px(px(12.))
                    .pt(px(if on_line { 8. } else { 12. }))
                    .pb(px(12.))
                    .child(draw(&key, window, cx))
                    .into_any_element()
            }
            Row::Quiet(file) => {
                let text = self.files.get(file as usize).and_then(|file| rows::quiet(file)).unwrap_or_default();
                div().p(px(12.)).text_color(cx.colors().text_faint).child(text).into_any_element()
            }
            Row::End(_) => div().h(px(24.)).into_any_element(),
            Row::Title(name) => {
                let c = cx.colors();
                let line = c.line;
                div()
                    .row()
                    .h(px(40.))
                    .px(px(12.))
                    .pt(px(8.))
                    .when(index > 0, |el| el.border_t_1().border_color(line))
                    .type_small()
                    .text_color(c.text_faint)
                    .child(self.key(name))
                    .into_any_element()
            }
            Row::Excerpt(name) => self.excerpt(index, name, cx),
        }
    }

    fn head(&self, index: u32, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let Some(file) = self.files.get(index as usize) else { return div().into_any_element() };
        let c = *cx.colors();
        let (folder, name) = split(&file.path);
        let folded = self.is_folded(index);
        let is_read = self.read.as_ref().map(|read| read.contains(&file.path));
        let lit = self.cursor == Some(Row::File(index));
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.fold(index, !this.is_folded(index), cx));
        let mark = is_read.map(|is_read| {
            let click = cx.listener(move |this, _: &ClickEvent, _, cx| this.mark_read(index, !is_read, cx));
            let button = Button::new(
                (if id == "file" { "read" } else { "sticky-read" }, index as usize),
                if is_read { "Viewed" } else { "Mark viewed" },
            );
            let button = if is_read { button.before(Icon::Check).tip("Mark not viewed") } else { button };
            button.quiet().small().on_click(click)
        });
        div()
            .id((id, index as usize))
            .test_support()
            .role(Role::Heading)
            .aria_label(file.path.clone())
            .row()
            .gap(px(8.))
            .h(px(HEAD))
            .pl(px(12.))
            .pr(px(12.))
            .bg(if lit { c.hover } else { c.pane })
            .border_b_1()
            .border_color(c.line)
            .cursor_pointer()
            .child(div().strong().flex_none().child(name.to_string()))
            .child(div().min_w_0().truncate().text_color(c.text_faint).child(about(file, folder)))
            .when(folded, |el| {
                el.child(icon(Icon::ChevronRight).size(px(size::ICON_SMALL)).flex_none().text_color(c.text_faint))
            })
            .child(div().flex_1())
            .children(mark)
            .on_click(toggle)
            .into_any_element()
    }

    fn gap(&self, index: usize, file: u32, block: u32, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let Some(gap) = self.files.get(file as usize).and_then(|file| file.gap(block)) else {
            return div().into_any_element();
        };
        let text = match gap.count {
            Some(count) => words::count(count as usize, "line"),
            None => "Rest of file".into(),
        };
        let lit = self.cursor == Some(Row::Gap { file, block });
        let is_last = gap.count.is_none();
        div()
            .id(("gap", index))
            .test_support()
            .role(Role::Button)
            .aria_label(format!("Show {text}"))
            .row()
            .gap(px(8.))
            .h(px(HEAD))
            .px(px(12.))
            .border_t_1()
            .when(!is_last, |el| el.border_b_1())
            .border_color(c.line)
            .text_color(c.text_faint)
            .when(lit, |el| el.bg(c.hover))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover).text_color(c.text_soft))
            .child(icon(if is_last { Icon::ArrowDown } else { Icon::ArrowUp }).size(px(13.)).flex_none())
            .child(div().flex_none().child(text))
            .child(div().min_w_0().truncate().child(gap.context.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_gap(file, block, cx)))
            .into_any_element()
    }

    fn block_head(&self, file: u32, block: u32, cx: &mut Context<Self>) -> AnyElement {
        let file = self.files.get(file as usize);
        let path = file.map(|file| file.path.clone()).unwrap_or_default();
        let start = file.and_then(|file| file.start(block)).cloned();
        let (line, context) = start.map_or((0, SharedString::default()), |start| (start.line, start.context));
        let revert = cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.emit(DiffEvent::Revert { path: path.clone(), line, context: context.clone() });
        });
        let button = Button::new(("revert-block", line as usize), "Revert block").small().quiet().on_click(revert);
        ui::Row::new(("block-head", line as usize))
            .min_h(px(HEAD))
            .px(px(12.))
            .rounded(px(0.))
            .type_small()
            .text_color(cx.colors().text_faint)
            .child(format!("line {line}"))
            .end(button)
            .into_any_element()
    }

    fn line(
        &self,
        index: usize,
        (file, block, line): (u32, u32, u32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(content) = self.files.get(file as usize).and_then(|file| file.line(block, line)) else {
            return div().into_any_element();
        };
        let runs = self
            .colors
            .get(file as usize)
            .and_then(Option::as_ref)
            .and_then(|colors| colors.get(block as usize)?.get(line as usize).cloned());
        let row = Row::Line { file, block, line };
        let lit = self.cursor == Some(row) && self.focus.is_focused(window);
        let drawn = code::Line {
            old: content.old,
            new: content.new,
            kind: content.kind(),
            text: content.text.clone(),
            runs,
            both: true,
            lit,
        };
        let c = *cx.colors();
        div()
            .id(("line", index))
            .test_support()
            .relative()
            .w_full()
            .group("line")
            .child(code::wrapped(index, drawn, cx))
            .when(self.can_write, |el| {
                el.child(
                    div()
                        .id(("write", index))
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Comment on this line")
                        .absolute()
                        .left(px(45.))
                        .top(px(1.))
                        .w(px(28.))
                        .h(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(size::RADIUS_SMALL))
                        .bg(c.inverse)
                        .invisible()
                        .group_hover("line", |s| s.visible())
                        .cursor_pointer()
                        .child(icon(Icon::Plus).size(px(12.)).text_color(c.on_inverse))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.cursor = Some(row);
                            this.write(row, cx);
                        })),
                )
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.cursor = Some(row);
                cx.notify();
            }))
            .into_any_element()
    }

    /// The place of a note in the short view.
    fn excerpt(&self, index: usize, name: rows::Name, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let Some((_, spot)) = self.notes.iter().find(|(other, _)| *other == name).cloned() else {
            return div().into_any_element();
        };
        let (_, file) = split(&spot.path);
        let removed = if spot.side == DiffSide::Old { ", removed by the PR" } else { "" };
        let place = format!("line {}{removed}", spot.line);
        let has_file = self.files.iter().any(|file| file.path == spot.path);
        let path = spot.path.clone();
        let show = cx.listener(move |this, _: &ClickEvent, _, cx| this.reveal(&path, Some(spot.line), cx));
        div()
            .row()
            .gap(px(8.))
            .h(px(HEAD))
            .px(px(12.))
            .border_b_1()
            .when(index > 0, |el| el.border_t_1())
            .border_color(c.line)
            .child(div().strong().flex_none().child(file.to_string()))
            .child(div().min_w_0().truncate().text_color(c.text_faint).child(place))
            .child(div().flex_1())
            .when(has_file, |el| el.child(Button::new(("show", index), "View file").quiet().small().on_click(show)))
            .into_any_element()
    }
}

/// `a/b/c.py` gives `a/b` and `c.py`.
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

fn about(file: &File, folder: &str) -> String {
    let state = match (&file.old_path, file.status) {
        (Some(old), FileStatus::Renamed) => format!("renamed from {old}"),
        (_, FileStatus::Added) => "new file".into(),
        (_, FileStatus::Deleted) => "deleted".into(),
        _ => String::new(),
    };
    words::join([folder.to_string(), state])
}
