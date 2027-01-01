//! The window that starts something: a question for Claude, or a ticket that the text names. The text stays when the
//! window closes.

use crate::{
    client::{Ask as _, News},
    go::{self, Target},
    health::Health,
    thread::composer::{Composer, ComposerEvent},
    tickets::{act, starts},
};
use protocol::{
    Attachment, Command, NewThread, Outgoing, RowOf, SendWhen, Subject, ThreadId, TicketId, TurnId, WorkspaceId,
    replica::Touch,
};
use ui::prelude::*;

/// The tickets to start that an empty text offers.
const IDEAS: usize = 3;

/// A ticket that the text names.
struct Named {
    key: String,
    /// `None` while the app does not know it.
    ticket: Option<TicketId>,
    step: Step,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Offered,
    Asked,
    Failed(String),
}

pub struct AskView {
    workspace: WorkspaceId,
    composer: Entity<Composer>,
    health: Entity<Health>,
    named: Option<Named>,
    ideas: Vec<TicketId>,
    _composer: Subscription,
    _drawn: Subscription,
    _news: Subscription,
}

impl EventEmitter<DismissEvent> for AskView {}

impl AskView {
    pub fn new(workspace: WorkspaceId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let client = cx.client();
        cx.new(|cx| {
            let composer = Composer::new(None, window, cx);
            composer.update(cx, |composer, cx| composer.set_workspace(workspace.clone(), cx));
            Self {
                _composer: cx.subscribe_in(&composer, window, Self::hear),
                _drawn: cx.observe(&composer, |_, _, cx| cx.notify()),
                _news: cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| {
                    if matches!(news, News::Touch(Touch::Ticket(_))) && this.named.is_some() {
                        this.look(window, cx);
                    }
                }),
                workspace,
                composer,
                health: Health::new(cx),
                named: None,
                ideas: Vec::new(),
            }
        })
    }

    /// The window opens. The tickets to start can have changed since the last time.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        let rows = cx.replica().board(&self.workspace).into_iter();
        let tickets = rows.filter_map(|row| if let RowOf::Ticket(ticket) = row.of { Some(ticket) } else { None });
        self.ideas = tickets.filter(|ticket| starts(ticket, cx)).take(IDEAS).collect();
        cx.notify();
    }

    pub fn attach(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| composer.attach(attachment, cx));
    }

    /// Puts the start of a message in the box.
    pub fn write(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| composer.quote(text, window, cx));
    }

    fn hear(&mut self, _: &Entity<Composer>, event: &ComposerEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ComposerEvent::Send { text, attachments, .. } => self.send(text, attachments, window, cx),
            ComposerEvent::Changed => self.look(window, cx),
            ComposerEvent::OpenNamed => self.open_named(window, cx),
            _ => {}
        }
    }

    fn send(&mut self, text: &str, attachments: &[Attachment], window: &mut Window, cx: &mut Context<Self>) {
        let (id, workspace) = (ThreadId::new(), self.workspace.clone());
        let composer = self.composer.read(cx);
        let (mode, model, effort) = (composer.mode, composer.model.clone(), composer.effort);
        let subjects = composer.repos.iter().map(|repo| Subject::Repo { repo: repo.clone() }).collect();
        cx.command(Command::CreateThread(NewThread { id: id.clone(), workspace, subjects, mode, model, effort }));
        cx.command(Command::Send(Outgoing {
            thread: id.clone(),
            turn: TurnId::new(),
            text: text.into(),
            attachments: attachments.to_vec(),
            when: SendWhen::Now,
        }));
        self.leave(Target::Thread(id), window, cx);
    }

    fn leave(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.named = None;
        cx.emit(DismissEvent);
        window.dispatch_action(Box::new(go::Go(target)), cx);
    }

    /// Finds the ticket that the text names. Without a tracker, a key is only a text.
    fn look(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text(cx);
        let tickets = &cx.replica().tickets;
        let key = act::key_in(&text, cx.settings().tracker.url.as_deref()).filter(|_| !tickets.is_empty());
        let ticket = |key: &str| tickets.values().find(|ticket| ticket.key == key).map(|ticket| ticket.id.clone());
        let named = key.map(|key| {
            let step = self.named.take().filter(|named| named.key == key).map_or(Step::Offered, |named| named.step);
            Named { ticket: ticket(&key), key, step }
        });
        self.named = named;
        if let Some(Named { step: Step::Asked, ticket: Some(ticket), .. }) = &self.named {
            return self.show(ticket.clone(), window, cx);
        }
        // The app cannot open a ticket that the tracker refused. Enter sends its text again.
        let names = self.named.as_ref().is_some_and(|named| !matches!(named.step, Step::Failed(_)));
        self.composer.update(cx, |composer, cx| composer.set_names(names, cx));
        cx.notify();
    }

    fn show(&mut self, ticket: TicketId, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| {
            composer.clear(window, cx);
            composer.set_names(false, cx);
        });
        self.leave(Target::Ticket(ticket), window, cx);
    }

    /// Opens the ticket. The engine first reads one that the app does not know.
    fn open_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(named) = self.named.as_mut().filter(|named| named.step != Step::Asked) else { return };
        if let Some(ticket) = named.ticket.clone() {
            return self.show(ticket, window, cx);
        }
        named.step = Step::Asked;
        let key = named.key.clone();
        let text = self.composer.read(cx).text(cx);
        let text = if act::is_link(text.trim()) { text.trim().to_string() } else { key.clone() };
        let sent = cx.attempt(Command::WatchTicket { text });
        cx.spawn_in(window, async move |this, cx| {
            let answer = sent.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(named) = this.named.as_mut().filter(|named| named.key == key) else { return };
                if let Err(refusal) = answer {
                    named.step = Step::Failed(refusal.detail);
                }
                this.look(window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn named_ticket(&self, named: &Named, cx: &App) -> AnyElement {
        let ticket = named.ticket.as_ref().and_then(|ticket| cx.replica().tickets.get(ticket));
        let card = match (ticket, &named.step) {
            (Some(ticket), _) => {
                let line = act::said(ticket, cx).line;
                let line = if line.is_empty() { ticket.status.name.clone() } else { line };
                named_card(Some(act::mark(ticket)), ticket.title.clone(), line, ticket.key.clone(), cx)
            }
            (None, Step::Failed(why)) => named_card(None, named.key.clone(), why.clone(), "Not found", cx),
            (None, Step::Asked) => named_card(None, named.key.clone(), "Reads the ticket", "", cx),
            (None, Step::Offered) => named_card(None, named.key.clone(), "Not in your list", "Enter reads it", cx),
        };
        card.id("ask-named").test_support().aria_label(named.key.clone()).into_any_element()
    }

    /// The tickets that wait for a start, as examples of what to write.
    fn offered(&self, cx: &mut Context<Self>) -> AnyElement {
        let replica = cx.replica();
        let tickets: Vec<_> = self.ideas.iter().filter_map(|id| replica.tickets.get(id)).cloned().collect();
        let row = |(at, ticket): (usize, protocol::Ticket)| {
            let key = ticket.key.clone();
            let write = cx.listener(move |this, _: &ClickEvent, window, cx| this.write(&key, window, cx));
            let line = faint_line(format!("{}  {}", ticket.key, ticket.title), cx);
            Row::new(("idea", at)).name(ticket.key).child(line).on_click(write)
        };
        plain_rows(tickets.into_iter().enumerate().map(row).collect::<Vec<_>>()).into_any_element()
    }
}

impl Focusable for AskView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for AskView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drop = cx.listener(|this, paths: &ExternalPaths, window, cx| {
            let paths = paths.paths().to_vec();
            this.composer.update(cx, |composer, cx| composer.attach_paths(paths, cx));
            this.composer.focus_handle(cx).focus(window, cx);
        });
        let is_empty = self.composer.read(cx).is_empty(cx);
        let under = match &self.named {
            Some(named) => Some(self.named_ticket(named, cx)),
            None if is_empty && !self.ideas.is_empty() => Some(self.offered(cx)),
            None => None,
        };
        let foot = self.composer.update(cx, |composer, cx| composer.foot(cx));
        let text = plain_rows([self.health.clone().into_any_element(), self.composer.clone().into_any_element()]);
        ask_card(text, under, foot, cx).id("ask").test_support().on_drop(drop)
    }
}
