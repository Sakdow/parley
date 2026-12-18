//! One terminal: its grid, its keys, its selection and its mouse.

use super::{
    cells,
    grid::{self, Cursor, Grid, LINE, Picture},
    input::{self, MouseEvent},
    select::{Selection, Span, Spot, Unit},
    sessions::Sessions,
};
use crate::client::{Ask as _, News, Screen};
use protocol::{Command, Live, Query, Reply, TerminalId, keys};
use std::{ops::Range, time::Duration};
use ui::{console, prelude::*};

const LEFT: Pixels = px(16.);
const TOP: Pixels = px(8.);
/// A shell draws its line again for each size, so a drag of the edge sends only some of them.
const RESIZE: Duration = Duration::from_millis(30);

pub enum ScreenEvent {
    Relaunch,
}

pub struct ScreenView {
    id: TerminalId,
    focus: FocusHandle,
    grid: Grid,
    cell: Pixels,
    origin: Point<Pixels>,
    size: Option<(u16, u16)>,
    resize: Task<()>,
    selection: Option<Selection>,
    pending: Option<String>,
    wheel: f32,
    menu: Option<Point<Pixels>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ScreenEvent> for ScreenView {}

impl ScreenView {
    pub fn new(id: TerminalId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let focus = cx.focus_handle();
            let client = cx.client();
            let news = cx.subscribe(&client, |this: &mut Self, _, news, cx| match news {
                News::Live(live) => this.hear(live, cx),
                News::Loaded => {
                    this.grid.forget();
                    cx.notify();
                }
                _ => {}
            });
            let sessions = Sessions::global(cx);
            if sessions.read(cx).get(&id).is_some_and(|session| session.started) {
                Self::catch_up(&id, cx);
            }
            let focused = cx.on_focus(&focus, window, |this, _, cx| this.tell_focus(true, cx));
            let blurred = cx.on_blur(&focus, window, |this, _, cx| this.tell_focus(false, cx));
            Self {
                id,
                focus,
                grid: Grid::default(),
                cell: console::cell(cx),
                origin: Point::default(),
                size: None,
                resize: Task::ready(()),
                selection: None,
                pending: None,
                wheel: 0.,
                menu: None,
                _subscriptions: vec![news, focused, blurred],
            }
        })
    }

    /// The frames have only the rows that change, so a view that opens late asks for all of them.
    fn catch_up(id: &TerminalId, cx: &mut Context<Self>) {
        let answer = cx.ask(Query::Terminal { terminal: id.clone() });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::Terminal(frame)) = answer.await else { return };
            let _ = this.update(cx, |this, cx| {
                let id = this.id.clone();
                cx.client().update(cx, |client, _| client.live.terminals.entry(id).or_default().apply(&frame));
                this.grid.forget();
                cx.notify();
            });
        })
        .detach();
    }

    fn hear(&mut self, live: &Live, cx: &mut Context<Self>) {
        match live {
            Live::Terminal { terminal, frame } if *terminal == self.id => {
                self.grid.changed(frame.lines.iter().map(|(row, _)| *row));
                cx.notify();
            }
            Live::TerminalClosed { terminal, .. } if *terminal == self.id => cx.notify(),
            _ => {}
        }
    }

    fn screen<'a>(&self, cx: &'a App) -> Option<&'a Screen> {
        cx.live().terminals.get(&self.id)
    }

    fn modes(&self, cx: &App) -> keys::Modes {
        self.screen(cx).map(|screen| screen.modes).unwrap_or_default()
    }

    fn has_ended(&self, cx: &App) -> bool {
        self.screen(cx).is_some_and(|screen| screen.ended.is_some())
    }

    fn send(&self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if !bytes.is_empty() && !self.has_ended(cx) {
            cx.command(Command::TypeTerminal { terminal: self.id.clone(), bytes });
        }
    }

    /// Something that the user types shows the last rows again.
    fn type_bytes(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.selection = None;
        self.scroll(i32::MIN, cx);
        self.send(bytes, cx);
        cx.notify();
    }

    fn tell_focus(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.modes(cx).focus {
            self.send(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() }, cx);
        }
        cx.notify();
    }

    /// A positive number shows older rows.
    fn scroll(&mut self, lines: i32, cx: &mut Context<Self>) {
        let Some(screen) = self.screen(cx) else { return };
        let lines = lines.clamp(-(screen.below as i32), screen.history as i32);
        if lines != 0 {
            cx.command(Command::ScrollTerminal { terminal: self.id.clone(), lines });
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        let Some((key, modifiers)) = input::key_of(&event.keystroke) else { return };
        cx.stop_propagation();
        if self.has_ended(cx) {
            if key == keys::Key::Enter {
                cx.emit(ScreenEvent::Relaunch);
            }
            return;
        }
        let bytes = keys::encode_key(key, modifiers, self.modes(cx));
        self.type_bytes(bytes, cx);
    }

    fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let bytes = keys::encode_paste(text, self.modes(cx));
        self.type_bytes(bytes, cx);
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.paste_text(&text, cx);
        }
    }

    /// The engine joins the lines that the width cut, so it gives the text and not the grid.
    fn copy(&mut self, primary: bool, cx: &mut Context<Self>) {
        let Some(screen) = self.screen(cx) else { return };
        let top = i64::from(screen.history);
        let Some((from, to)) = self.selection.and_then(|selection| selection.cells(top, screen.cols)) else { return };
        let answer = cx.ask(Query::TerminalText { terminal: self.id.clone(), from, to });
        cx.spawn(async move |_, cx| {
            let Ok(Reply::Text(text)) = answer.await else { return };
            cx.update(|cx| {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                if primary {
                    return cx.write_to_primary(ClipboardItem::new_string(text));
                }
                if !primary {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            });
        })
        .detach();
    }

    /// The cell under the pointer, and the closest border between two cells.
    fn spot(&self, at: Point<Pixels>, cx: &App) -> Option<((u16, u16), Spot)> {
        let screen = self.screen(cx)?;
        let x = (at.x - self.origin.x) / self.cell;
        let row = ((at.y - self.origin.y) / LINE).floor().clamp(0., (screen.lines.len().max(1) - 1) as f32) as u16;
        let last = screen.cols.saturating_sub(1);
        let cell = x.floor().clamp(0., f32::from(last)) as u16;
        let border = x.round().clamp(0., f32::from(screen.cols)) as u16;
        Some(((cell, row), (i64::from(screen.history) + i64::from(row), border)))
    }

    fn span(&self, unit: Unit, at: Point<Pixels>, cx: &App) -> Option<Span> {
        let ((col, row), border) = self.spot(at, cx)?;
        let screen = self.screen(cx)?;
        Some(match unit {
            Unit::Cell => Span { from: border, to: border },
            Unit::Word => {
                let (from, to) = cells::word(screen.lines.get(usize::from(row))?, col);
                Span { from: (border.0, from), to: (border.0, to) }
            }
            Unit::Line => Span { from: (border.0, 0), to: (border.0, screen.cols) },
        })
    }

    fn report(&mut self, event: MouseEvent, at: Point<Pixels>, held: Modifiers, cx: &mut Context<Self>) -> bool {
        let modes = self.modes(cx);
        if held.shift || modes.mouse == keys::Mouse::Off {
            return false;
        }
        let Some((cell, _)) = self.spot(at, cx) else { return false };
        let held = keys::Modifiers { shift: held.shift, alt: held.alt, ctrl: held.control };
        if let Some(bytes) = input::mouse_report(event, cell, held, modes) {
            self.send(bytes, cx);
        }
        true
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let button = match event.button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            MouseButton::Navigate(_) => return,
        };
        if self.report(MouseEvent::Down(button), event.position, event.modifiers, cx) {
            return;
        }
        match event.button {
            MouseButton::Left => {
                let unit = match event.click_count {
                    1 => Unit::Cell,
                    2 => Unit::Word,
                    _ => Unit::Line,
                };
                match (&mut self.selection, event.modifiers.shift) {
                    (Some(_), true) => self.drag(event.position, cx),
                    _ => self.selection = self.span(unit, event.position, cx).map(|span| Selection::new(unit, span)),
                }
            }
            MouseButton::Middle =>
            {
                #[cfg(any(target_os = "linux", target_os = "freebsd"))]
                if let Some(text) = cx.read_from_primary().and_then(|item| item.text()) {
                    self.paste_text(&text, cx);
                }
            }
            _ => self.menu = Some(event.position),
        }
        cx.notify();
    }

    fn drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(unit) = self.selection.map(|selection| selection.unit) else { return };
        let bottom = self.origin.y + LINE * f32::from(self.size.map_or(0, |(_, rows)| rows));
        if at.y < self.origin.y {
            self.scroll(1, cx);
        } else if at.y > bottom {
            self.scroll(-1, cx);
        }
        if let (Some(span), Some(selection)) = (self.span(unit, at, cx), &mut self.selection) {
            selection.extend(span);
            cx.notify();
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let button = event.pressed_button.and_then(|button| match button {
            MouseButton::Left => Some(0),
            MouseButton::Middle => Some(1),
            MouseButton::Right => Some(2),
            MouseButton::Navigate(_) => None,
        });
        if self.report(MouseEvent::Move(button), event.position, event.modifiers, cx) {
            return;
        }
        if button == Some(0) {
            self.drag(event.position, cx);
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.report(MouseEvent::Up(0), event.position, event.modifiers, cx) {
            return;
        }
        if self.selection.is_some_and(|selection| selection.span().is_none()) {
            self.selection = None;
        }
        self.copy(true, cx);
        cx.notify();
    }

    fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.wheel += event.delta.pixel_delta(LINE * 3.).y / LINE;
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        let lines = lines as i32;
        if lines == 0 {
            return;
        }
        let turn = if lines > 0 { MouseEvent::WheelUp } else { MouseEvent::WheelDown };
        let modes = self.modes(cx);
        if modes.mouse != keys::Mouse::Off && !event.modifiers.shift {
            for _ in 0..lines.abs() {
                self.report(turn, event.position, event.modifiers, cx);
            }
        } else if modes.alt_screen && modes.alternate_scroll {
            let key = if lines > 0 { keys::Key::Up } else { keys::Key::Down };
            let bytes = keys::encode_key(key, keys::Modifiers::default(), modes);
            self.send(bytes.repeat(lines.unsigned_abs() as usize), cx);
        } else {
            self.scroll(lines, cx);
        }
    }

    /// Opens the terminal at the first size, then follows the size of the panel.
    fn measure(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.origin = bounds.origin + point(LEFT, TOP);
        let cols = ((bounds.size.width - LEFT * 2.) / self.cell).floor().clamp(8., 500.) as u16;
        let rows = ((bounds.size.height - TOP * 1.5) / LINE).floor().clamp(2., 300.) as u16;
        if self.size == Some((cols, rows)) {
            return;
        }
        let first = self.size.replace((cols, rows)).is_none();
        let sessions = Sessions::global(cx);
        let started = sessions.read(cx).get(&self.id).is_some_and(|session| session.started);
        let id = self.id.clone();
        if first && !started {
            sessions.update(cx, |sessions, cx| sessions.start(&id, (cols, rows), cx));
            return;
        }
        self.resize = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(RESIZE).await;
            cx.update(|cx| cx.command(Command::ResizeTerminal { terminal: id, cols, rows }));
        });
    }

    fn picture(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Option<Picture> {
        self.measure(bounds, cx);
        let client = cx.client();
        let screen = client.read(cx).live.terminals.get(&self.id)?;
        let top = i64::from(screen.history);
        let selected = self.selection.iter().flat_map(|selection| {
            let rows = 0..screen.lines.len() as u16;
            rows.filter_map(move |row| {
                let (from, to) = selection.on_line(top + i64::from(row), screen.cols)?;
                Some((row, from, to))
            })
        });
        let focused = self.focus.is_focused(window) && window.is_window_active();
        let cursor = screen.cursor.filter(|_| screen.ended.is_none()).map(|(col, row)| {
            let char = screen.lines.get(usize::from(row)).and_then(|runs| cells::char_at(runs, col));
            let wide = char.is_some_and(|char| unicode_width::UnicodeWidthChar::width(char) == Some(2));
            let under = char.filter(|char| focused && *char != ' ');
            Cursor {
                col,
                row,
                cells: if wide { 2 } else { 1 },
                focused,
                under: under.map(|char| grid::under_cursor(char, window, cx)),
            }
        });
        let all = (screen.history + screen.below + screen.lines.len() as u32) as f32;
        let thumb = (screen.below > 0)
            .then(|| (screen.history as f32 / all, (screen.history as f32 + screen.lines.len() as f32) / all));
        Some(Picture {
            origin: self.origin,
            cell: self.cell,
            selected: selected.collect(),
            cursor,
            pending: self.pending.as_deref().map(|text| grid::pending(text, window, cx)),
            thumb,
            rows: self.grid.rows(&screen.lines, self.cell, window, cx),
        })
    }

    fn menu(&self, at: Point<Pixels>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let act = |act: fn(&mut Self, &mut Context<Self>)| {
            let this = this.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = None;
                    act(this, cx);
                    cx.notify();
                });
            }
        };
        let mut menu = Menu::new("terminal-menu").width(220.);
        if self.selection.is_some() {
            menu = menu
                .item("Copier", act(|this, cx| this.copy(false, cx)))
                .icon(Icon::Copy)
                .key(crate::keys::of::<input::Copy>(cx));
        }
        let menu = menu
            .item("Coller", act(|this, cx| this.paste(cx)))
            .icon(Icon::Attach)
            .key(crate::keys::of::<input::Paste>(cx))
            .item("Effacer l’écran", act(|this, cx| this.type_bytes(vec![0x0c], cx)))
            .icon(Icon::Trash)
            .key("Ctrl L");
        floating_at(at, menu, move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.menu = None;
                cx.notify();
            });
        })
    }
}

impl Focusable for ScreenView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The text of the keyboard. The system gives it after the dead keys and the accents.
impl EntityInputHandler for ScreenView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.pending.as_ref().map(|text| 0..text.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.pending = None;
        self.type_bytes(text.as_bytes().to_vec(), cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending = (!text.is_empty()).then(|| text.to_string());
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (col, row) = self.screen(cx)?.cursor?;
        let at = self.origin + point(self.cell * f32::from(col), LINE * f32::from(row));
        Some(Bounds::new(at, size(self.cell, LINE)))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

impl Render for ScreenView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.terminal").entered();
        let below = self.screen(cx).map_or(0, |screen| screen.below);
        let title = self.screen(cx).and_then(|screen| screen.title.clone());
        let (view, focus) = (cx.entity(), self.focus.clone());
        let prepare = {
            let view = view.clone();
            move |bounds, window: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| this.picture(bounds, window, cx))
            }
        };
        let paint = move |bounds, picture: Option<Picture>, window: &mut Window, cx: &mut App| {
            window.handle_input(&focus, ElementInputHandler::new(bounds, view), cx);
            if let Some(picture) = picture {
                window.with_content_mask(Some(ContentMask { bounds }), |window| picture.paint(bounds, window, cx));
            }
        };
        div()
            .id("terminal-screen")
            .test_support()
            .role(gpui_kit::accesskit::Role::Terminal)
            .aria_label(title.unwrap_or_else(|| "Terminal".into()))
            .key_context(input::CONTEXT)
            .track_focus(&self.focus)
            .tab_index(0)
            .relative()
            .size_full()
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &input::Copy, _, cx| this.copy(false, cx)))
            .on_action(cx.listener(|this, _: &input::Paste, _, cx| this.paste(cx)))
            .on_action(cx.listener(|this, _: &input::PageOlder, _, cx| this.scroll(this.page(), cx)))
            .on_action(cx.listener(|this, _: &input::PageNewer, _, cx| this.scroll(-this.page(), cx)))
            .on_action(cx.listener(|this, _: &input::Oldest, _, cx| this.scroll(i32::MAX, cx)))
            .on_action(cx.listener(|this, _: &input::Newest, _, cx| this.scroll(i32::MIN, cx)))
            .on_any_mouse_down(cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::wheel))
            .child(canvas(prepare, paint).size_full())
            .when(below > 0, |el| {
                let newest = cx.listener(|this, _: &ClickEvent, _, cx| this.scroll(i32::MIN, cx));
                let button = Button::new("newest", "Revenir en bas").small().before(Icon::ArrowDown).on_click(newest);
                let raised = cx.colors().raised;
                el.child(
                    div()
                        .absolute()
                        .right(px(16.))
                        .bottom(px(10.))
                        .rounded(px(size::RADIUS))
                        .bg(raised)
                        .cursor_default()
                        .child(button),
                )
            })
            .children(self.menu.map(|at| self.menu(at, cx)))
    }
}

impl ScreenView {
    fn page(&self) -> i32 {
        self.size.map_or(1, |(_, rows)| i32::from(rows) - 1)
    }
}
