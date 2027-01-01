//! The page of one ticket: what it says, its fields, its comments, and the steps that Claude follows for it.

use super::{
    act,
    body::{Line, Show},
    flow::{FlowChanged, FlowEditor},
    menus::{Called, Closed, PeopleMenu, Role, StatusMenu},
    steps::StepsView,
};
use crate::{
    client::{Ask as _, News},
    go::Target,
    words,
};
use gpui_kit::component::input::{InputEvent, TextareaState};
use protocol::{
    HeldComment, Person, PlannedStep, Query, Reply, RepoId, SendState, Ticket, TicketId, TicketPage, TicketWords,
    Timestamp, Work, WorkspaceId, replica::Touch,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Duration,
};
use ui::prelude::*;

/// A shorter wait shows nothing, so the page does not blink.
const PATIENCE: Duration = Duration::from_millis(300);
const NOTE_ROWS: usize = 6;
const COMMENT_ROWS: usize = 12;

/// What the user wrote on a ticket and did not send. It stays while the app is open.
#[derive(Clone, Default)]
pub(super) struct Draft {
    note: String,
    comment: String,
    called: Vec<Person>,
    answers: HashMap<String, String>,
    steps: Option<Vec<PlannedStep>>,
    repos: Option<Vec<RepoId>>,
}

#[derive(Default)]
struct Drafts(HashMap<TicketId, Draft>);

impl Global for Drafts {}

/// The page of the ticket has something that a start from a list would not give to Claude.
pub(super) fn has_start(ticket: &TicketId, cx: &App) -> bool {
    let draft = cx.try_global::<Drafts>().and_then(|drafts| drafts.0.get(ticket));
    draft.is_some_and(|draft| {
        let has_words = !draft.note.is_empty() || !draft.answers.is_empty();
        has_words || draft.steps.is_some() || draft.repos.is_some()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    Ticket,
    /// The steps, before the start.
    Steps,
}

/// Where a menu opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Spot {
    /// Under its fact, in the head of the page.
    Head,
    /// Under its field, beside the text.
    Field,
    /// At the click, for a button at the bottom of the page.
    Click(Point<Pixels>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Open {
    Status(Spot),
    Person(Role),
    More,
    Repos(Spot),
}

/// What the tracker gives when a page opens.
#[derive(Default)]
pub(super) struct Pages {
    pub page: Option<Rc<TicketPage>>,
    pub read_at: Option<Timestamp>,
    pub failed: Option<String>,
    pub is_slow: bool,
    /// The state of the ticket at the last question, so that a change reads it again.
    of: Option<(Timestamp, u32)>,
    _read: Option<Task<()>>,
}

pub struct TicketView {
    pub(super) ticket: TicketId,
    pub(super) workspace: Option<WorkspaceId>,
    /// The steps of the last work on the ticket.
    steps: Option<Entity<StepsView>>,
    pub(super) tab: Tab,
    pub(super) flow: Entity<FlowEditor>,
    pub(super) list: ListState,
    pub(super) lines: Vec<Line>,
    /// The width of the page at its last frame.
    pub(super) width: f32,
    /// The description that `words` reads.
    source: Option<String>,
    pub(super) words: TicketWords,
    pub(super) text: SharedString,
    pub(super) answers: Vec<(String, Entity<TextareaState>)>,
    pub(super) pages: Pages,
    pub(super) show: Show,
    pub(super) shows_checks: bool,
    /// The long comments that show whole.
    pub(super) whole: HashSet<String>,
    pub(super) menu: Option<(Open, Option<AnyView>)>,
    _menu: Vec<Subscription>,
    pub(super) comment: Entity<TextareaState>,
    /// The people that the user chose for the comment. The tracker needs their identifiers.
    pub(super) called: Vec<Person>,
    pub(super) note: Entity<TextareaState>,
    /// The seconds before the comment leaves. The clock of the app can be fixed, so the page counts them.
    pub(super) leaves: Option<u32>,
    _count: Option<Task<()>>,
    pub(super) starting: bool,
    /// The user writes before the comments arrive, and they push the box down.
    pub(super) starts_to_write: bool,
    focus: FocusHandle,
    _heard: Vec<Subscription>,
}

impl TicketView {
    pub fn new(ticket: TicketId, workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let draft = cx.default_global::<Drafts>().0.get(&ticket).cloned().unwrap_or_default();
        let crew = &cx.replica().settings.crew;
        let steps = draft.steps.clone().unwrap_or_else(|| crew.planned(&crew.first_list()));
        let flow = FlowEditor::new(steps, workspace.clone(), window, cx);
        // The first frame has no measure of the page yet.
        let width = f32::from(window.viewport_size().width) - size::SIDEBAR;
        cx.new(|cx| {
            let comment = area("Comment in Jira", &draft.comment, COMMENT_ROWS, window, cx);
            let note = area("Tell Claude what the ticket does not say", &draft.note, NOTE_ROWS, window, cx);
            let heard = vec![
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news, window, cx| {
                    this.hear(news, window, cx);
                }),
                cx.subscribe(&comment, |this: &mut Self, _, event: &InputEvent, cx| this.typed(event, cx)),
                cx.subscribe(&note, |this: &mut Self, _, event: &InputEvent, cx| this.typed(event, cx)),
                cx.subscribe(&flow, |this: &mut Self, _, _: &FlowChanged, cx| {
                    this.keep(cx);
                    cx.notify();
                }),
            ];
            let mut this = Self {
                ticket,
                workspace,
                steps: None,
                tab: Tab::Ticket,
                flow,
                list: ListState::new(0, ListAlignment::Top, px(400.)),
                lines: Vec::new(),
                width,
                source: None,
                words: TicketWords::default(),
                text: SharedString::default(),
                answers: Vec::new(),
                pages: Pages::default(),
                show: Show::Comments,
                shows_checks: false,
                whole: HashSet::new(),
                menu: None,
                _menu: Vec::new(),
                comment,
                called: draft.called,
                note,
                leaves: None,
                _count: None,
                starting: false,
                starts_to_write: false,
                focus: cx.focus_handle(),
                _heard: heard,
            };
            this.refresh(window, cx);
            this
        })
    }

    pub fn id(&self) -> &TicketId {
        &self.ticket
    }

    pub fn steps(&self) -> Option<&Entity<StepsView>> {
        self.steps.as_ref()
    }

    /// Opens the tab of a step. Before the start, all the steps are in one tab.
    pub fn show_step(&mut self, step: usize, window: &mut Window, cx: &mut Context<Self>) {
        match &self.steps {
            Some(steps) => steps.update(cx, |steps, cx| steps.show_step(step, window, cx)),
            None => {
                self.tab = Tab::Steps;
                cx.notify();
            }
        }
    }

    pub(super) fn shown<'a>(&self, cx: &'a App) -> Option<&'a Ticket> {
        cx.replica().tickets.get(&self.ticket)
    }

    pub(super) fn work<'a>(&self, cx: &'a App) -> Option<&'a Work> {
        cx.replica().work_on(&self.ticket)
    }

    fn hear(&mut self, news: &News, window: &mut Window, cx: &mut Context<Self>) {
        let is_mine = match news {
            News::Loaded | News::Touch(Touch::Shell | Touch::Work(_) | Touch::Pull(_)) => true,
            News::Touch(Touch::Ticket(ticket)) => *ticket == self.ticket,
            News::Touch(Touch::Thread(thread)) => {
                let (is_its, asked) = (self.work(cx).is_some_and(|work| work.thread == *thread), self.asked(cx).len());
                is_its && asked > 0 && !self.lines.contains(&Line::Asked(asked))
            }
            _ => false,
        };
        if is_mine {
            self.refresh(window, cx);
        }
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_work(window, cx);
        let Some(ticket) = self.shown(cx).cloned() else { return cx.notify() };
        if self.source.as_ref() != Some(&ticket.body) {
            let _span = tracing::debug_span!("ticket.words").entered();
            self.words = ticket.words();
            self.text = self.words.text.clone().into();
            self.source = Some(ticket.body.clone());
            self.make_answers(window, cx);
        }
        let state = (ticket.updated_at, ticket.comments);
        if self.pages.of != Some(state) {
            self.pages.of = Some(state);
            self.read(cx);
        }
        self.count_down(ticket.outbox.as_ref(), cx);
        self.arrange(cx);
        cx.notify();
    }

    /// The page of the steps takes its place when Claude starts, and shows the last work on the ticket.
    fn follow_work(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.work(cx).map(|work| work.id.clone());
        if now.as_ref() == self.steps.as_ref().map(|steps| steps.read(cx).id()) {
            return;
        }
        let was_here = self.focus.contains_focused(window, cx);
        self.steps = now.map(|work| StepsView::new(work, window, cx));
        self.starting = false;
        if let Some(steps) = self.steps.as_ref().filter(|_| was_here) {
            steps.focus_handle(cx).focus(window, cx);
        }
    }

    fn make_answers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = cx.default_global::<Drafts>().0.get(&self.ticket).cloned().unwrap_or_default();
        let known = std::mem::take(&mut self.answers);
        for question in self.words.questions.clone() {
            let field = known.iter().find(|(asked, _)| *asked == question).map(|(_, field)| field.clone());
            let field = field.unwrap_or_else(|| {
                let text = draft.answers.get(&question).cloned().unwrap_or_default();
                let field = area("Your answer", &text, NOTE_ROWS, window, cx);
                self._heard.push(cx.subscribe(&field, |this: &mut Self, _, event: &InputEvent, cx| {
                    this.typed(event, cx);
                }));
                field
            });
            self.answers.push((question, field));
        }
    }

    fn typed(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                self.keep(cx);
                cx.notify();
            }
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
            _ => {}
        }
    }

    /// Keeps what the user wrote, so that another page does not lose it.
    pub(super) fn keep(&mut self, cx: &mut Context<Self>) {
        let answers = self.answers.iter().map(|(question, field)| (question.clone(), text_of(field, cx)));
        let answers = answers.filter(|(_, text)| !text.is_empty()).collect();
        let (note, comment) = (text_of(&self.note, cx), text_of(&self.comment, cx));
        let steps = self.flow.read(cx).steps().to_vec();
        let crew = &cx.replica().settings.crew;
        let steps = Some(steps).filter(|steps| *steps != crew.planned(&crew.first_list()));
        let draft = cx.default_global::<Drafts>().0.entry(self.ticket.clone()).or_default();
        *draft = Draft { note, comment, called: self.called.clone(), answers, steps, repos: draft.repos.take() };
    }

    /// Claude has what the user wrote for the start. The comment did not leave, so it stays.
    pub(super) fn forget(&self, cx: &mut Context<Self>) {
        let drafts = &mut cx.default_global::<Drafts>().0;
        let Some(Draft { comment, called, .. }) = drafts.remove(&self.ticket) else { return };
        if !comment.is_empty() {
            drafts.insert(self.ticket.clone(), Draft { comment, called, ..Draft::default() });
        }
    }

    /// Where Claude works on it: what the user chose, else what the ticket and the last works say.
    pub(super) fn repos(&self, cx: &App) -> Vec<RepoId> {
        let chosen = cx.try_global::<Drafts>().and_then(|drafts| drafts.0.get(&self.ticket)?.repos.clone());
        chosen.unwrap_or_else(|| {
            let guess = self.shown(cx).zip(self.workspace.as_ref());
            guess.map(|(ticket, workspace)| cx.replica().repos_of_ticket(ticket, workspace)).unwrap_or_default()
        })
    }

    pub(super) fn choose_repo(&mut self, repo: RepoId, cx: &mut Context<Self>) {
        let mut repos = self.repos(cx);
        match repos.iter().position(|chosen| *chosen == repo) {
            Some(at) => drop(repos.remove(at)),
            None => repos.push(repo),
        }
        cx.default_global::<Drafts>().0.entry(self.ticket.clone()).or_default().repos = Some(repos);
        cx.notify();
    }

    /// Reads the comments, the history and the statuses that the tracker offers.
    pub(super) fn read(&mut self, cx: &mut Context<Self>) {
        let asked = cx.ask(Query::Ticket { ticket: self.ticket.clone() });
        self.pages._read = Some(cx.spawn(async move |this, cx| {
            let slow = cx.background_executor().timer(PATIENCE);
            let slow = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    slow.await;
                    let _ = this.update(cx, |this, cx| {
                        this.pages.is_slow = true;
                        cx.notify();
                    });
                }
            });
            let read = asked.await;
            drop(slow);
            let _ = this.update(cx, |this, cx| {
                this.pages.is_slow = false;
                match read {
                    Ok(Reply::Ticket(page)) => {
                        this.pages.page = Some(Rc::new(*page));
                        (this.pages.read_at, this.pages.failed) = (Some(cx.now()), None);
                    }
                    Ok(_) => {}
                    Err(refusal) => this.pages.failed = Some(words::refusal_line(&refusal)),
                }
                this.arrange(cx);
                cx.notify();
            });
        }));
    }

    fn count_down(&mut self, held: Option<&HeldComment>, cx: &mut Context<Self>) {
        let Some(SendState::Held { at }) = held.map(|held| &held.send) else {
            (self.leaves, self._count) = (None, None);
            return;
        };
        if self.leaves.is_some() {
            return;
        }
        // The clocks of the engine and of the window differ by some milliseconds.
        let left = (at.since(cx.now()).as_millis() + 500) / 1000;
        self.leaves = Some(u32::try_from(left).unwrap_or_default());
        self._count = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let left = this.update(cx, |this, cx| {
                    this.leaves = this.leaves.map(|left| left.saturating_sub(1));
                    cx.notify();
                    this.leaves
                });
                if !matches!(left, Ok(Some(1..))) {
                    return;
                }
            }
        }));
    }

    pub(super) fn open(&mut self, menu: Open, window: &mut Window, cx: &mut Context<Self>) {
        let ticket = self.ticket.clone();
        let page = self.pages.page.clone();
        let (view, closed) = match menu {
            Open::Status(spot) => {
                let at = match spot {
                    Spot::Click(at) => Some(at),
                    Spot::Head | Spot::Field => None,
                };
                let menu = StatusMenu::new(ticket, page.as_deref(), at, window, cx);
                let closed = cx.subscribe_in(&menu, window, |this, _, _: &Closed, window, cx| this.close(window, cx));
                (Some(AnyView::from(menu)), vec![closed])
            }
            Open::Person(role) => {
                let menu = PeopleMenu::new(ticket, role, window, cx);
                let closed = cx.subscribe_in(&menu, window, |this, _, _: &Closed, window, cx| this.close(window, cx));
                let called = cx.subscribe_in(&menu, window, |this, _, Called(person): &Called, window, cx| {
                    this.close(window, cx);
                    this.called.push(person.clone());
                    this.call(Some(person), "", window, cx);
                });
                (Some(AnyView::from(menu)), vec![closed, called])
            }
            Open::More | Open::Repos(_) => (None, Vec::new()),
        };
        (self.menu, self._menu) = (Some((menu, view)), closed);
        cx.notify();
    }

    pub(super) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.menu, self._menu) = (None, Vec::new());
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn is_open(&self, menu: Open) -> bool {
        self.menu.as_ref().is_some_and(|(open, _)| *open == menu)
    }

    /// The open menu, when it is this one.
    pub(super) fn menu_of(&self, menu: Open) -> Option<AnyView> {
        self.menu.as_ref().filter(|(open, _)| *open == menu).and_then(|(_, view)| view.clone())
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if self.menu.is_some() && keys.key == "escape" {
            self.close(window, cx);
            return cx.stop_propagation();
        }
        if keys.key != "enter" || !keys.modifiers.secondary(cx) || self.menu.is_some() {
            return;
        }
        // From the box of the comment, the key never starts Claude.
        if self.comment.focus_handle(cx).is_focused(window) {
            self.send(window, cx);
        } else if self.steps.is_none() {
            self.start(window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn head(&mut self, ticket: &Ticket, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let url = ticket.url.clone();
        let status = SubjectFact::new("ticket-status", ticket.status.name.clone())
            .dot(Dot::hue(act::hue(ticket.status.stage, cx)))
            .menu()
            .open(self.menu_of(Open::Status(Spot::Head)))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.open(Open::Status(Spot::Head), window, cx);
            }));
        let key = SubjectFact::new("ticket-key", ticket.key.clone())
            .icon(Icon::Ticket)
            .tip("Open in Jira")
            .on_click(move |_, _, cx| cx.open_url(&url));
        let more = Button::icon("ticket-more", Icon::More, "More")
            .quiet()
            .selected(self.is_open(Open::More))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.open(Open::More, window, cx)));
        let menu = self.is_open(Open::More).then(|| self.more(ticket, cx));
        let mut chips = match &self.steps {
            Some(steps) => steps.update(cx, |steps, cx| steps.chips(cx)),
            None => Vec::new(),
        };
        chips.push(with_menu(more, menu).into_any_element());
        SubjectHead::new(act::mark(ticket).size(32.), ticket.title.clone())
            .fact(status)
            .fact(key)
            .facts(self.places(cx))
            .children(chips)
    }

    fn more(&self, ticket: &Ticket, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (url, link) = (ticket.url.clone(), ticket.url.clone());
        let act = |act: fn(&mut Self, &Ticket, &mut Window, &mut Context<Self>), cx: &mut Context<Self>| {
            let this = cx.weak_entity();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.close(window, cx);
                    if let Some(ticket) = this.shown(cx).cloned() {
                        act(this, &ticket, window, cx);
                    }
                });
            }
        };
        let close = act(|_, _, _, _| {}, cx);
        let menu = Menu::new("ticket-menu")
            .width(220.)
            .item("Open in Jira", {
                let close = close.clone();
                move |event, window, cx| {
                    close(event, window, cx);
                    cx.open_url(&url);
                }
            })
            .icon(Icon::External)
            .item("Copy link", move |event, window, cx| {
                close(event, window, cx);
                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                crate::go::tell("Link copied", None, window, cx);
            })
            .icon(Icon::Link)
            .item("Read again", act(|this, _, _, cx| this.read(cx), cx))
            .icon(Icon::Refresh)
            .item(if ticket.later { "Out of Later" } else { "Keep for later" }, act(Self::flip_later, cx))
            .icon(Icon::Clock);
        let steps = self.steps.clone().filter(|steps| steps.read(cx).can_end(cx));
        let menu = match steps {
            Some(steps) => {
                let this = cx.weak_entity();
                let end = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.close(window, cx));
                    steps.update(cx, |steps, cx| steps.end(window, cx));
                };
                menu.item("End the work", end).icon(Icon::Stop).apart()
            }
            None => menu,
        };
        let this = cx.weak_entity();
        floating(Place::BelowRight, menu, move |window, cx| {
            let _ = this.update(cx, |this, cx| this.close(window, cx));
        })
    }
}

/// A text of one line that grows with its words.
fn area(
    placeholder: &'static str,
    text: &str,
    rows: usize,
    window: &mut Window,
    cx: &mut Context<TicketView>,
) -> Entity<TextareaState> {
    let text = text.to_string();
    cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, rows).placeholder(placeholder).default_value(text))
}

pub(super) fn text_of(field: &Entity<TextareaState>, cx: &App) -> String {
    field.read(cx).value().trim().to_string()
}

impl Focusable for TicketView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.steps.as_ref().map_or_else(|| self.focus.clone(), |steps| steps.focus_handle(cx))
    }
}

impl Render for TicketView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.ticket").entered();
        let Some(ticket) = self.shown(cx).cloned() else {
            let empty = Empty::new(Icon::Ticket, "This ticket is not here", "Jira does not give it to the app.")
                .child(Button::new("all-tickets", "All tickets").on_click(crate::go::go(Target::Tickets)));
            return ticket_root("ticket", "Ticket", &self.focus).child(empty);
        };
        let head = self.head(&ticket, cx);
        let menu = match &self.menu {
            Some((Open::Status(Spot::Click(_)), view)) => view.clone().map(IntoElement::into_any_element),
            Some((Open::Repos(spot @ Spot::Click(_)), _)) => Some(self.repo_menu(*spot, cx)),
            _ => None,
        };
        let page = ticket_root("ticket", ticket.title.clone(), &self.focus)
            .capture_key_down(cx.listener(Self::key_down))
            .children(menu)
            .child(head);
        let Some(steps) = self.steps.clone() else {
            let body = match self.tab {
                Tab::Ticket => self.body(cx),
                Tab::Steps => self.plan(cx),
            };
            let dock = match cx.replica().is_over(&ticket) {
                true => self.over(&ticket.status, cx),
                false => self.dock(&ticket, window, cx),
            };
            return page.child(self.tabs(&ticket, cx)).child(body).child(dock);
        };
        let tabs = steps.update(cx, |steps, cx| steps.tabs(cx));
        let is_ticket = steps.read(cx).on_ticket();
        let page = page.child(tabs);
        match is_ticket {
            true => page.child(ticket_beside(steps, self.body(cx), cx)),
            false => page.child(ticket_rest(steps)),
        }
    }
}
