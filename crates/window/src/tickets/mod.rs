//! The tickets of the tracker, and the page of one ticket.

pub mod act;
mod body;
mod calls;
mod draw;
pub mod flow;
mod menus;
pub mod row;
mod start;
pub mod step_form;
mod steps;
mod view;

pub use draw::starts;
pub use steps::StepsView;
pub use view::TicketView;

use crate::{
    client::{Ask as _, News},
    go::{Go, Target},
};
use act::Said;
use gpui_kit::component::input::{InputEvent, InputState};
use menus::{Closed, StatusMenu};
use protocol::{Command, Live, Refusal, TicketId, TicketPlace, Timestamp, WorkspaceId, replica::Touch};
use std::time::Duration;
use ui::prelude::*;

/// A shorter wait shows nothing, so an empty page does not blink.
const PATIENCE: Duration = Duration::from_millis(300);
/// A link that arrives in one piece opens at once. The user does not type this much between two frames.
const PASTED: usize = 8;

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Head,
    /// The tracker did not answer.
    Trouble,
    Group {
        place: TicketPlace,
        count: usize,
    },
    Row {
        ticket: TicketId,
        said: Said,
    },
    /// No row, and why.
    Nothing,
    End,
}

/// A ticket that the user names and that is not in the list.
#[derive(Debug, Clone, PartialEq)]
struct Named {
    key: String,
    /// What the engine reads: the link, or the key.
    text: String,
    step: Step,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Offered,
    Asked,
    Failed(String),
}

pub struct TicketsPage {
    workspace: Option<WorkspaceId>,
    search: Entity<InputState>,
    /// The size of the search at its last change.
    typed: usize,
    lines: Vec<Line>,
    picked: Option<TicketId>,
    named: Option<Named>,
    /// The open menu of a status.
    menu: Option<(TicketId, Entity<StatusMenu>, Subscription)>,
    /// The last read of the tracker, and why it failed.
    read: Option<(Timestamp, Option<Refusal>)>,
    /// The engine had the time to send the tickets.
    settled: bool,
    list: ListState,
    focus: FocusHandle,
    _wait: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl TicketsPage {
    pub fn new(workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search Jira, or paste a link"));
            let subscriptions = [
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => {
                        this.settled = true;
                        this.refresh(cx);
                    }
                    News::Touch(Touch::Shell | Touch::Ticket(_) | Touch::Work(_) | Touch::Pull(_)) => this.refresh(cx),
                    News::Live(live) => this.heard(live, window, cx),
                    _ => {}
                }),
                cx.subscribe_in(&search, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.searched(window, cx);
                    }
                }),
            ];
            let mut this = Self {
                workspace,
                search,
                typed: 0,
                lines: Vec::new(),
                picked: None,
                named: None,
                menu: None,
                read: None,
                settled: false,
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                focus: cx.focus_handle(),
                _wait: cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PATIENCE).await;
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        this.settled = true;
                        this.refresh(cx);
                    });
                }),
                _subscriptions: subscriptions,
            };
            this.refresh(cx);
            this
        })
    }

    fn heard(&mut self, live: &Live, window: &mut Window, cx: &mut Context<Self>) {
        match live {
            Live::TrackerRead { at, refusal, .. } => {
                self.read = Some((*at, refusal.clone()));
                self.refresh(cx);
            }
            Live::TicketFound { text, found } => {
                let Some(named) = self.named.as_mut().filter(|named| named.text == *text) else { return };
                match found {
                    Ok(ticket) => self.open(ticket.clone(), window, cx),
                    Err(refusal) => {
                        named.step = Step::Failed(refusal.detail.clone());
                        cx.notify();
                    }
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, ticket: TicketId, window: &mut Window, cx: &mut Context<Self>) {
        self.clear(window, cx);
        window.dispatch_action(Box::new(Go(Target::Ticket(ticket))), cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        (self.named, self.typed) = (None, 0);
        self.refresh(cx);
    }

    fn searched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_string();
        let is_pasted = act::is_link(&text) && text.len() > self.typed + PASTED;
        self.typed = text.len();
        self.picked = None;
        self.list.scroll_to(ListOffset::default());
        self.refresh(cx);
        if is_pasted {
            self.enter(window, cx);
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("tickets.rows").entered();
        let text = self.search.read(cx).value().trim().to_string();
        let key = act::key_in(&text);
        let mut lines = vec![Line::Head];
        if self.read.as_ref().is_some_and(|(_, refusal)| refusal.is_some()) {
            lines.push(Line::Trouble);
        }
        let head = lines.len();
        let tickets = cx.replica().tickets_by_place().into_iter().filter(|(_, ticket)| match &key {
            Some(key) => ticket.key == *key,
            None => ticket.has_words(&text),
        });
        let mut group = None;
        for (place, ticket) in tickets {
            if group.is_none_or(|(known, _)| known != place) {
                group = Some((place, lines.len()));
                lines.push(Line::Group { place, count: 0 });
            }
            if let Some(Line::Group { count, .. }) = group.and_then(|(_, at)| lines.get_mut(at)) {
                *count += 1;
            }
            lines.push(Line::Row { ticket: ticket.id.clone(), said: act::said(ticket, cx) });
        }
        let is_empty = lines.len() == head;
        lines.push(if is_empty { Line::Nothing } else { Line::End });
        let named = key.map(|key| (if act::is_link(&text) { text.clone() } else { key.clone() }, key));
        self.named = named.and_then(|(text, key)| match self.named.take() {
            // The ticket can come in the list before the answer that opens it.
            Some(named) if named.text == text && (is_empty || named.step == Step::Asked) => Some(named),
            _ => is_empty.then_some(Named { key, text, step: Step::Offered }),
        });
        if self.lines != lines {
            let top = self.list.logical_scroll_top();
            self.list.reset(lines.len());
            self.list.scroll_to(top);
            self.lines = lines;
        }
        let is_here = self.picked.as_ref().is_some_and(|picked| self.tickets().any(|ticket| ticket == picked));
        if !is_here {
            let first = self.tickets().next().cloned();
            self.picked = first.filter(|_| !text.is_empty());
        }
        cx.notify();
    }

    fn tickets(&self) -> impl Iterator<Item = &TicketId> {
        self.lines.iter().filter_map(|line| if let Line::Row { ticket, .. } = line { Some(ticket) } else { None })
    }

    /// Opens the chosen row, or reads the ticket that the user names.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (&self.picked, self.named.is_some()) {
            (Some(picked), _) => self.open(picked.clone(), window, cx),
            (None, true) => self.follow(cx),
            (None, false) => {}
        }
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(named) = self.named.as_mut().filter(|named| named.step != Step::Asked) else { return };
        named.step = Step::Asked;
        let text = named.text.clone();
        let sent = cx.attempt(Command::WatchTicket { text: text.clone() });
        cx.spawn(async move |this, cx| {
            let Err(refusal) = sent.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(named) = this.named.as_mut().filter(|named| named.text == text) {
                    named.step = Step::Failed(refusal.detail);
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn open_status(&mut self, ticket: TicketId, window: &mut Window, cx: &mut Context<Self>) {
        let menu = StatusMenu::new(ticket.clone(), None, None, window, cx);
        let closed = cx.subscribe_in(&menu, window, |this, _, _: &Closed, window, cx| {
            this.menu = None;
            this.focus.focus(window, cx);
            cx.notify();
        });
        self.menu = Some((ticket, menu, closed));
        cx.notify();
    }

    fn start(&mut self, ticket: TicketId, window: &mut Window, cx: &mut Context<Self>) {
        row::start(&ticket, self.workspace.as_ref(), window, cx);
    }

    /// The arrows move in the list, also while the user searches. Enter opens the row.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let searches = self.search.focus_handle(cx).is_focused(window);
        if self.menu.is_some() || !(searches || self.focus.is_focused(window)) {
            return;
        }
        match (event.keystroke.key.as_str(), modifiers.modified()) {
            ("down", false) => self.step(1, cx),
            ("up", false) => self.step(-1, cx),
            ("enter", false) => self.enter(window, cx),
            ("enter", true) if modifiers.secondary(cx) => {
                let Some(ticket) = self.picked.clone().filter(|ticket| draw::starts(ticket, cx)) else { return };
                self.start(ticket, window, cx);
            }
            ("escape", false) if searches => {
                self.clear(window, cx);
                self.focus.focus(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let tickets: Vec<_> = self.tickets().cloned().collect();
        let here = self.picked.as_ref().and_then(|picked| tickets.iter().position(|ticket| ticket == picked));
        let next = here.map_or(0, |here| here.saturating_add_signed(by).min(tickets.len().saturating_sub(1)));
        self.picked = tickets.get(next).cloned();
        let is_picked = |line: &Line| matches!(line, Line::Row { ticket, .. } if Some(ticket) == self.picked.as_ref());
        if let Some(line) = self.lines.iter().position(is_picked) {
            // The head of the page comes back with its first row.
            self.list.scroll_to_reveal_item(if line <= 2 { 0 } else { line });
        }
        cx.notify();
    }
}

impl Focusable for TicketsPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl Render for TicketsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.tickets").entered();
        let item = cx.processor(|this: &mut Self, index: usize, _, cx| this.line(index, cx));
        board_page("tickets", "Tickets", &self.focus, list(self.list.clone(), item).size_full())
            .capture_key_down(cx.listener(Self::key_down))
    }
}
