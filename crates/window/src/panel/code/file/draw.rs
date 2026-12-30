//! The editor with what floats over it, and the files that have no text to show.

use super::{FileView, Fixes, State, language::Card};
use crate::{
    client::Ask as _,
    panel::code::{Wish, pick, text, waiting},
    words,
};
use gpui_kit::component::input::{Enter, MoveDown, MoveUp, RopeExt as _};
use protocol::{Attachment, Level};
use std::time::Duration;
use ui::prelude::*;

const CARD: f32 = 430.;
/// Below this, a card over the word would leave the editor.
const ROOM: f32 = 120.;

impl FileView {
    /// The lines that the user chose, from 1. A selection that ends at the start of a line does not take it.
    fn picked(&self, cx: &App) -> Option<(u32, u32)> {
        if !self.shows_text() {
            return None;
        }
        let editor = self.editor.read(cx);
        let range = editor.selected_range();
        if range.is_empty() {
            return None;
        }
        let (text, from) = (editor.text(), text::place(editor.text(), range.start).0);
        let (to, column) = text::place(text, range.end);
        Some((from, if column == 1 && to > from { to - 1 } else { to }))
    }

    /// Gives the chosen lines to Claude, or the whole file.
    pub fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.scope.can_ask() {
            return cx.propagate();
        }
        let (repo, path) = self.key();
        let attachment = match self.picked(cx) {
            None => Attachment::File { repo, path },
            Some((from, to)) => {
                let rope = self.editor.read(cx).text();
                let range = rope.line_start_offset(from as usize - 1)..rope.line_end_offset(to as usize - 1);
                Attachment::lines(repo, path, (from, to), rope.slice(range).to_string())
            }
        };
        self.scope.attach(attachment, window, cx);
    }

    fn bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (from, to) = self.picked(cx).filter(|(from, to)| to > from)?;
        let ask = self.scope.can_ask().then(|| cx.listener(|this, _: &ClickEvent, window, cx| this.attach(window, cx)));
        let copy = cx.listener(|this, _: &ClickEvent, _, cx| {
            let editor = this.editor.read(cx);
            let text = editor.text().slice(editor.selected_range()).to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        });
        Some(pick::bar((to - from + 1) as usize, ask, copy, cx))
    }

    fn card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.card.as_ref()?;
        let c = *cx.colors();
        let top = self.editor.read(cx).input_bounds().top();
        let (anchor, at) = if card.at.top() - top > px(ROOM) {
            (Anchor::BottomLeft, card.at.origin - point(px(12.), px(3.)))
        } else {
            (Anchor::TopLeft, card.at.bottom_left() + point(px(-12.), px(3.)))
        };
        let soft = |text: SharedString| div().px(px(12.)).text_color(c.text_soft).child(text);
        let problem = card.problem.as_ref().map(|problem| {
            let tone = match problem.level {
                Level::Error => c.removed,
                Level::Warning => c.hues.amber,
                Level::Info | Level::Hint => c.text_faint,
            };
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(12.))
                .pt(px(9.))
                .child(icon(Icon::Warning).size(px(size::ICON_SMALL)).mt(px(3.)).flex_none().text_color(tone))
                .child(div().fill().child(problem.text.clone()))
                .child(div().flex_none().type_small().pt(px(2.)).text_color(c.text_faint).child(problem.source.clone()))
        });
        let hover = card.hover.as_ref().map(|hover| {
            let about = Some(hover.text.clone()).filter(|text| !text.is_empty());
            div()
                .col()
                .pt(px(9.))
                .gap(px(4.))
                .when(problem.is_some(), |el| el.mt(px(9.)).border_t_1().border_color(c.line))
                .child(
                    div()
                        .id("signature")
                        .px(px(12.))
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .type_code()
                        .child(hover.signature.clone()),
                )
                .children(about.map(|text| soft(text.into())))
        });
        let note = card.note.clone().map(|note| soft(note).pt(px(9.)));
        let has_footer = card.problem.is_some() || card.hover.is_some();
        let body = div()
            .id("card")
            .test_support()
            .floating(cx)
            .rounded(px(size::RADIUS_CARD))
            .occlude()
            .type_body()
            .text_color(c.text)
            .col()
            .pb(px(if has_footer { 0. } else { 9. }))
            .when_else(has_footer, |el| el.w(px(CARD)), |el| el.max_w(px(CARD)))
            .on_hover(cx.listener(|this, over: &bool, _, cx| if *over { this.keep_card() } else { this.hide_card(cx) }))
            .children(problem)
            .children(hover)
            .children(note)
            .when(has_footer, |el| el.child(self.card_actions(card, cx)));
        let at = anchored().anchor(anchor).position(at).snap_to_window_with_margin(px(8.)).child(body);
        Some(deferred(at).with_priority(1).into_any_element())
    }

    fn card_actions(&self, card: &Card, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let start = card.range.start;
        // The actions work on the name under the cursor, so the click puts it there first.
        let act = |run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| {
                this.editor.update(cx, |editor, cx| {
                    editor.set_selected_range(start..start, cx);
                    editor.focus(window, cx);
                });
                run(this, window, cx);
            })
        };
        let item = |id: &'static str, label: &'static str, key: &'static str| {
            div()
                .id(id)
                .test_support()
                .role(accesskit::Role::Button)
                .row()
                .gap(px(6.))
                .type_small()
                .text_color(c.text_soft)
                .cursor_pointer()
                .hover(move |s| s.text_color(c.text))
                .child(label)
                .child(key_hint(key, cx))
        };
        let fix = card.problem.is_some().then(|| item("fix", "Fix", "Alt Enter").on_click(act(Self::fixes)));
        let known = card.hover.is_some();
        div()
            .row()
            .gap(px(18.))
            .h(px(34.))
            .px(px(12.))
            .mt(px(9.))
            .border_t_1()
            .border_color(c.line)
            .children(fix)
            .when(known, |el| {
                el.child(item("definition", "Definition", "F12").on_click(act(Self::definition)))
                    .child(item("see-references", "References", "Shift F12").on_click(act(Self::references)))
                    .child(item("rename", "Rename", "F2").on_click(act(Self::rename)))
            })
            .into_any_element()
    }

    fn fixes_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Fixes { at, problem, fixes, chosen } = self.fixes.as_ref()?;
        let c = *cx.colors();
        let ask = self.scope.can_ask().then_some("Ask Claude");
        let labels = fixes.iter().map(|fix| fix.title.clone()).chain(ask.map(String::from));
        let rows: Vec<_> = labels
            .enumerate()
            .map(|(index, label)| {
                let glyph = if index < fixes.len() { Icon::Edit } else { Icon::Skill };
                Row::new(("fix", index))
                    .name(label.clone())
                    .selected(index == *chosen)
                    .start(icon(glyph).text_color(c.text_faint))
                    .child(div().fill().truncate().child(label))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick_fix(index, window, cx)))
            })
            .collect();
        let none =
            rows.is_empty().then(|| div().px(px(8.)).py(px(4.)).text_color(c.text_faint).child("No quick fixes here"));
        let menu = div()
            .id("fixes")
            .test_support()
            .role(accesskit::Role::Menu)
            .floating(cx)
            .type_body()
            .text_color(c.text)
            .col()
            .w(px(320.))
            .p(px(4.))
            .child(
                div()
                    .type_small()
                    .text_color(c.text_faint)
                    .px(px(8.))
                    .pt(px(4.))
                    .pb(px(2.))
                    .child(problem.text.clone()),
            )
            .children(rows)
            .children(none);
        let this = cx.weak_entity();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.forget(cx));
        };
        Some(floating_at(*at, menu, close).into_any_element())
    }

    fn step_fix(&mut self, by: isize, cx: &mut Context<Self>) {
        let count = usize::from(self.scope.can_ask());
        let Some(fixes) = &mut self.fixes else { return cx.propagate() };
        let last = (fixes.fixes.len() + count).saturating_sub(1);
        fixes.chosen = fixes.chosen.saturating_add_signed(by).min(last);
        cx.stop_propagation();
        cx.notify();
    }

    fn pick_fix(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Fixes { problem, fixes, .. }) = self.fixes.take() else { return };
        match fixes.into_iter().nth(index) {
            Some(fix) => cx.emit(Wish::Edit { repo: self.repo.clone(), edits: fix.edits, old: None }),
            None => {
                let (repo, path) = self.key();
                let (from, to) = (problem.place.line, problem.end_line);
                let text = format!("{}\n{}", problem.place.text, problem.text);
                self.scope.attach(Attachment::lines(repo, path, (from, to), text), window, cx);
            }
        }
        cx.notify();
    }

    fn rename_field(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rename = self.rename.as_ref()?;
        let c = *cx.colors();
        let (tone, help) = match &rename.note {
            Some(note) => (c.signal_text, note.clone()),
            None if rename.busy => (c.text_faint, "Finding usages…".into()),
            None => (c.text_faint, "Enter renames across the repo".into()),
        };
        let body = div()
            .id("rename-field")
            .test_support()
            .floating(cx)
            .rounded(px(size::RADIUS_CARD))
            .occlude()
            .type_body()
            .col()
            .gap(px(4.))
            .w(px(300.))
            .p(px(6.))
            .child(Field::new(&rename.field, "New name").code())
            .child(
                div()
                    .id("rename-help")
                    .test_support()
                    .aria_label(help.clone())
                    .type_small()
                    .px(px(6.))
                    .pb(px(2.))
                    .text_color(tone)
                    .child(help),
            );
        let at = rename.at.bottom_left() + point(px(-8.), px(4.));
        let at = anchored().position(at).snap_to_window_with_margin(px(8.)).child(body);
        Some(deferred(at).with_priority(1).into_any_element())
    }

    fn line_field(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.line.as_ref()?;
        let c = *cx.colors();
        let field = div()
            .id("line-field")
            .test_support()
            .floating(cx)
            .rounded(px(size::RADIUS_CARD))
            .occlude()
            .row()
            .gap(px(8.))
            .w(px(220.))
            .h(px(36.))
            .px(px(12.))
            .child(div().flex_none().text_color(c.text_faint).child("Line"))
            .child(Field::new(&line.field, "Line number").bare().code());
        Some(div().absolute().top(px(8.)).right(px(16.)).child(field).into_any_element())
    }

    /// A tint over the line where a program stopped. The editor paints the line of the cursor over its own.
    fn band(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.marks.stopped()? as usize - 1;
        let (editor, color) = (self.editor.clone(), cx.colors().link.opacity(0.16));
        let band = canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                if let Some(at) = editor.read(cx).row_bounds(row) {
                    window.paint_quad(fill(at, color));
                }
            },
        );
        Some(div().absolute().size_0().child(band.size_0()).into_any_element())
    }

    /// The last author of the line of the cursor, after the text. It paints after the editor, whose rows
    /// have their place of this frame only then.
    fn author_note(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let row = self.rest?;
        let line = self.blame.iter().find(|line| line.line as usize == row + 1)?;
        let when = words::ago(cx.now(), line.at, cx.zone());
        let text: SharedString = format!("{}, {when}, {}", line.author, line.summary).into();
        let (editor, color) = (self.editor.clone(), cx.colors().text_faint);
        let note = canvas(
            |_, _, _| {},
            move |_, _, window, cx| {
                let state = editor.read(cx);
                let end = state.text().line_end_offset(row);
                let Some(at) = state.range_to_bounds(&(end..end)) else { return };
                let (style, area) = (window.text_style(), state.input_bounds());
                let run = TextRun { color, ..style.to_run(text.len()) };
                let size = style.font_size.to_pixels(window.rem_size());
                let shaped = window.text_system().shape_line(text, size, &[run], None);
                let origin = at.origin + point(px(28.), px(0.));
                window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
                    let _ = shaped.paint(origin, px(size::CODE_LINE), TextAlign::Left, None, window, cx);
                });
            },
        );
        Some(div().absolute().size_0().type_body().type_small().child(note.size_0()).into_any_element())
    }

    pub(super) fn copy_path(&self, cx: &mut Context<Self>) -> Button {
        let copy = cx.listener(|this, _: &ClickEvent, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(this.path.clone()));
        });
        Button::new("copy-path", "Copy path").on_click(copy)
    }

    fn unread(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = words::file_name(&self.path).to_string();
        let copy = self.copy_path(cx);
        Some(match &self.state {
            State::Ready => return None,
            State::Loading => {
                let text = div().p(px(16.)).text_color(cx.colors().text_faint).child("Reading file…");
                waiting("file-wait", text, cx)
            }
            State::Image(info) => self.image(info, cx),
            State::Binary => Empty::new(Icon::File, name, "Not a text file.").child(copy).into_any_element(),
            State::TooLarge => Empty::new(Icon::File, name, "Too large for the editor.").child(copy).into_any_element(),
            State::Missing => {
                let diff = cx.listener(|this, _: &ClickEvent, _, cx| {
                    cx.emit(Wish::Diff { repo: this.repo.clone(), path: Some(this.path.clone()) });
                });
                let empty = Empty::new(Icon::Trash, name, "No longer on disk.");
                let has_diff = self.scope.thread.is_some();
                let diff = Button::new("see-diff", "View Claude’s changes").on_click(diff);
                empty.when(has_diff, |el| el.child(diff)).into_any_element()
            }
            State::Failed(refusal) => {
                let (title, detail) = words::refusal(refusal);
                let again = cx.listener(|this, _: &ClickEvent, window, cx| this.check(Duration::ZERO, window, cx));
                Empty::new(Icon::Warning, title, detail)
                    .child(Button::new("again", "Retry").on_click(again))
                    .into_any_element()
            }
        })
    }
}

impl Render for FileView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.file").entered();
        let root = div().id("file").relative().col().size_full();
        if let Some(unread) = self.unread(cx) {
            return root.track_focus(&self.focus).child(unread);
        }
        if !self.shows_text() {
            let page = div().flex_1().min_h_0().child(self.preview(cx));
            return root.track_focus(&self.focus).children(self.banner(cx)).child(page);
        }
        let name = format!("Text of {}", words::file_name(&self.path));
        let editor = div()
            .id("editor")
            .test_support()
            .relative()
            .flex_1()
            .min_h_0()
            // The toolkit leaves 4 px on each side of the lines.
            .child(div().h_full().mx(px(-4.)).child(code_editor(&self.editor, name, cx)))
            .children(self.band(cx))
            .children(self.author_note(cx))
            .children(self.bar(cx))
            .children(self.line_field(cx));
        root.capture_any_mouse_down(cx.listener(Self::press))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.point(event.position, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.step_fix(1, cx)))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.step_fix(-1, cx)))
            .capture_action(cx.listener(|this, _: &Enter, window, cx| {
                if let Some(Fixes { chosen, .. }) = this.fixes {
                    this.pick_fix(chosen, window, cx);
                    cx.stop_propagation();
                }
            }))
            .children(self.banner(cx))
            .child(editor)
            .children(self.failure(cx))
            .children(self.card(cx))
            .children(self.fixes_menu(cx))
            .children(self.rename_field(cx))
            .children(self.gutter_menu(cx))
    }
}
