//! All the works of the workspace, the tickets, the reviews and the threads together, by who acts next.

mod draw;
mod say;

use crate::client::{Ask as _, News};
use protocol::{BoardRow, RowKind, RowOf, Stand, WorkspaceId, replica::Touch};
use std::time::Duration;
use ui::prelude::*;

/// The ages change without any event.
const MINUTE: Duration = Duration::from_secs(60);

/// The groups of the page, in their order. The finished works come after them, behind a button.
const GROUPS: [(Stand, &str); 7] = [
    (Stand::Yours, "Your turn"),
    (Stand::Working, "Claude working"),
    (Stand::Paused, "Paused"),
    (Stand::Others, "Waiting for others"),
    (Stand::ToStart, "To start"),
    (Stand::Later, "Later"),
    (Stand::Recent, "Recent threads"),
];

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Head,
    Group {
        name: &'static str,
        count: usize,
    },
    Row(BoardRow),
    Done {
        count: usize,
    },
    /// The end of the list, so the last row does not touch the edge of the window.
    End,
}

pub struct WorkPage {
    workspace: Option<WorkspaceId>,
    /// Shows one kind of work. `None` shows the three.
    kind: Option<RowKind>,
    shows_done: bool,
    rows: Vec<BoardRow>,
    lines: Vec<Line>,
    picked: Option<RowOf>,
    list: ListState,
    focus: FocusHandle,
    _news: Subscription,
    _clock: Task<()>,
}

impl WorkPage {
    pub fn new(workspace: Option<WorkspaceId>, _: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut this = Self {
                workspace,
                kind: None,
                shows_done: false,
                rows: Vec::new(),
                lines: Vec::new(),
                picked: None,
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                focus: cx.focus_handle(),
                _news: cx.subscribe(&cx.client(), |this: &mut Self, _, news: &News, cx| {
                    let is_about = |touch: &Touch| {
                        matches!(touch, Touch::Shell | Touch::Pull(_) | Touch::Ticket(_) | Touch::Work(_))
                    };
                    match news {
                        News::Touch(touch) if is_about(touch) => this.refresh(cx),
                        News::Loaded => this.refresh(cx),
                        _ => {}
                    }
                }),
                _clock: cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(MINUTE).await;
                        if this.update(cx, |_, cx| cx.notify()).is_err() {
                            return;
                        }
                    }
                }),
            };
            this.refresh(cx);
            this
        })
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("work.rows").entered();
        self.rows = self.workspace.as_ref().map(|workspace| cx.replica().board(workspace)).unwrap_or_default();
        self.lay(cx);
    }

    fn count(&self, kind: Option<RowKind>) -> usize {
        self.rows.iter().filter(|row| row.stand != Stand::Done && kind.is_none_or(|kind| row.of.kind() == kind)).count()
    }

    fn lay(&mut self, cx: &mut Context<Self>) {
        let shown: Vec<_> = self.rows.iter().filter(|row| self.kind.is_none_or(|kind| row.of.kind() == kind)).collect();
        let of = |stand: Stand| shown.iter().filter(move |row| row.stand == stand).map(|row| (*row).clone());
        let mut lines = vec![Line::Head];
        for (stand, name) in GROUPS {
            let count = of(stand).count();
            if count > 0 {
                lines.push(Line::Group { name, count });
                lines.extend(of(stand).map(Line::Row));
            }
        }
        let done = of(Stand::Done).count();
        if done > 0 {
            lines.push(Line::Done { count: done });
            if self.shows_done {
                lines.extend(of(Stand::Done).map(Line::Row));
            }
        }
        lines.push(Line::End);
        if self.lines != lines {
            let top = self.list.logical_scroll_top();
            self.list.reset(lines.len());
            self.list.scroll_to(top);
            self.lines = lines;
        }
        if self.picked.as_ref().is_some_and(|picked| !self.works().any(|work| work == picked)) {
            self.picked = None;
        }
        cx.notify();
    }

    fn works(&self) -> impl Iterator<Item = &RowOf> {
        self.lines.iter().filter_map(|line| if let Line::Row(row) = line { Some(&row.of) } else { None })
    }

    fn show(&mut self, kind: Option<RowKind>, cx: &mut Context<Self>) {
        self.kind = kind;
        self.list.scroll_to(ListOffset::default());
        self.lay(cx);
    }

    /// The arrows move in the list, and Enter opens the row.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() || !self.focus.is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "enter" => {
                let Some(picked) = &self.picked else { return };
                window.dispatch_action(Box::new(crate::go::Go(crate::go::page_of(picked))), cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let works: Vec<_> = self.works().cloned().collect();
        let here = self.picked.as_ref().and_then(|picked| works.iter().position(|work| work == picked));
        let next = here.map_or(0, |here| here.saturating_add_signed(by).min(works.len().saturating_sub(1)));
        self.picked = works.get(next).cloned();
        let is_picked = |line: &Line| matches!(line, Line::Row(row) if Some(&row.of) == self.picked.as_ref());
        if let Some(line) = self.lines.iter().position(is_picked) {
            // The head of the page comes back with its first row.
            self.list.scroll_to_reveal_item(if line <= 2 { 0 } else { line });
        }
        cx.notify();
    }
}

impl Focusable for WorkPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for WorkPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.work").entered();
        let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.line(index, window, cx));
        board_page("works", "Work", &self.focus, list(self.list.clone(), item).size_full())
            .capture_key_down(cx.listener(Self::key_down))
    }
}
