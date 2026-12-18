//! A message of the review on its line: its kind, its text, its proof and what to do with it.

use super::{
    join,
    text::{LiveText, Save},
};
use crate::{
    client::Ask as _,
    go::{Go, Target},
    keys,
    thread::{message_state, message_tone},
    words,
};
use gpui_kit::accesskit::Role;
use protocol::{Command, FixTarget, MessageId, MessageKind, MessageState, Proof, PullId, ReviewMessage, ThreadId};
use ui::prelude::*;

const KINDS: [MessageKind; 5] =
    [MessageKind::Blocking, MessageKind::Issue, MessageKind::Question, MessageKind::Suggestion, MessageKind::Nitpick];

/// The label that the forge shows before the message.
pub fn kind_label(kind: MessageKind) -> &'static str {
    match kind {
        MessageKind::Blocking => "issue (bloquant)",
        MessageKind::Issue => "issue (non bloquant)",
        MessageKind::Question => "question",
        MessageKind::Suggestion => "suggestion",
        MessageKind::Nitpick => "nitpick",
    }
}

/// The menu of the kinds, for a message and for one that the user writes.
pub fn kinds(
    id: SharedString,
    current: MessageKind,
    pick: impl Fn(MessageKind, &mut Window, &mut App) + Clone + 'static,
) -> Menu {
    KINDS.into_iter().fold(Menu::new(id).width(210.), |menu, kind| {
        let pick = pick.clone();
        menu.item(kind_label(kind), move |_, window, cx| pick(kind, window, cx)).checked(kind == current)
    })
}

/// The button that opens the menu of the kinds.
pub fn kind_button(id: SharedString, kind: MessageKind, cx: &App) -> Stateful<Div> {
    let c = *cx.colors();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(format!("Genre : {}", kind_label(kind)))
        .tab_index(0)
        .row()
        .flex_none()
        .gap(px(6.))
        .h(px(24.))
        .px(px(6.))
        .ml(px(-6.))
        .rounded(px(size::RADIUS_SMALL))
        .border_1()
        .border_color(c.line.opacity(0.))
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
        .focus_visible(move |s| s.border_color(c.link))
        .child(Dot::new(message_tone(kind)))
        .child(div().strong().child(kind_label(kind)))
        .child(icon(Icon::ChevronDown).size(px(13.)).text_color(c.text_faint))
}

#[derive(Clone, Copy, PartialEq)]
enum Open {
    Kind,
    Fix,
}

pub struct Card {
    id: MessageId,
    text: Entity<LiveText>,
    open: Option<Open>,
    proof: bool,
    /// The text of a message that only waits is on one line until the user asks for it.
    unfolded: bool,
    /// The text that Claude makes shorter. The button waits until it changes.
    shortens: Option<String>,
    _text: Subscription,
}

impl Card {
    pub fn new(id: MessageId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let text = cx.replica().messages.get(&id).map(|message| message.text.clone()).unwrap_or_default();
        cx.new(|cx| {
            let text = LiveText::new("Texte du message", &text, "Écrire le message", window, cx);
            Self {
                _text: cx.subscribe(&text, |this: &mut Self, _, Save(text), cx| {
                    cx.command(Command::EditMessage { message: this.id.clone(), text: Some(text.clone()), kind: None });
                }),
                id,
                text,
                open: None,
                proof: true,
                unfolded: false,
                shortens: None,
            }
        })
    }

    /// Takes the text of the engine. The panel calls it when the review changes.
    pub fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.replica().messages.get(&self.id).map(|message| message.text.clone()) else { return };
        if self.shortens.as_ref().is_some_and(|before| *before != text) {
            self.shortens = None;
        }
        self.text.update(cx, |input, cx| input.sync(&text, window, cx));
        cx.notify();
    }

    /// Sends what the user wrote and did not leave yet.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.text.update(cx, |text, cx| text.take(cx)) {
            cx.command(Command::EditMessage { message: self.id.clone(), text: Some(text), kind: None });
        }
    }

    fn message<'a>(&self, cx: &'a App) -> Option<&'a ReviewMessage> {
        cx.replica().messages.get(&self.id)
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        let Some(pull) = self.message(cx).filter(|m| m.state.is_editable()).map(|m| m.pull.clone()) else { return };
        cx.command(Command::SendMessages { pull, messages: vec![self.id.clone()], whole: false });
    }

    fn shorten(&mut self, cx: &mut Context<Self>) {
        self.save(cx);
        self.shortens = Some(self.text.read(cx).value(cx));
        let answer = cx.command_result(Command::Shorten { message: self.id.clone() });
        cx.spawn(async move |this, cx| {
            if answer.await.is_err() {
                let _ = this.update(cx, |this, cx| {
                    this.shortens = None;
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Asks the thread of the review to correct the code, or opens the list of the threads.
    fn fix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        let joined =
            self.message(cx).and_then(|m| cx.replica().pulls.get(&m.pull)).map(|pull| pull.review.joined.clone());
        match joined.flatten() {
            Some(thread) => {
                cx.command(Command::Fix { message: self.id.clone(), thread: FixTarget::Joined });
                window.dispatch_action(Box::new(Go(Target::Thread(thread))), cx);
            }
            None => self.toggle(Open::Fix, cx),
        }
    }

    fn toggle(&mut self, open: Open, cx: &mut Context<Self>) {
        self.open = (self.open != Some(open)).then_some(open);
        cx.notify();
    }

    fn close(this: WeakEntity<Self>) -> impl Fn(&mut Window, &mut App) + 'static {
        move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.open = None;
                cx.notify();
            });
        }
    }

    fn id(&self, part: &str) -> SharedString {
        format!("{part}-{}", self.id).into()
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary(cx) {
            self.send(cx);
            cx.stop_propagation();
        }
    }

    fn kind(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Div {
        let this = cx.weak_entity();
        let menu = (self.open == Some(Open::Kind)).then(|| {
            let (id, close) = (self.id.clone(), this.clone());
            let menu = kinds(self.id("kinds"), message.kind, move |kind, window, cx| {
                cx.command(Command::EditMessage { message: id.clone(), text: None, kind: Some(kind) });
                Self::close(close.clone())(window, cx);
            });
            floating(Place::Below, menu, Self::close(this))
        });
        div()
            .relative()
            .flex_none()
            .child(
                kind_button(self.id("kind"), message.kind, cx)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle(Open::Kind, cx)))
                    .test_support(),
            )
            .children(menu)
    }

    fn head(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let is_changed = message.original.as_ref().is_some_and(|original| *original != self.text.read(cx).value(cx));
        let reset = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.save(cx);
            cx.command(Command::ResetMessage { message: this.id.clone() });
        });
        div()
            .row()
            .gap(px(8.))
            .h(px(26.))
            .child(self.kind(message, cx))
            .child(div().fill().truncate().type_small().text_color(c.text_faint).child(message.title.clone()))
            .when(is_changed, |el| {
                el.child(
                    Button::new(self.id("reset"), "Modifié")
                        .before(Icon::Restore)
                        .tip("Remettre le texte de Claude")
                        .quiet()
                        .small()
                        .on_click(reset),
                )
            })
    }

    fn proof(&self, proof: &Proof, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let file = words::file_name(&proof.path);
        let label = format!("Preuve : {file}, ligne {}", proof.line);
        let target = self.message(cx).and_then(|message| proof_target(proof, &message.pull, cx));
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.proof = !this.proof;
            cx.notify();
        });
        div()
            .col()
            .gap(px(6.))
            .child(
                div().flex().child(
                    div()
                        .id(self.id("proof"))
                        .test_support()
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .aria_expanded(self.proof)
                        .tab_index(0)
                        .row()
                        .min_w_0()
                        .gap(px(6.))
                        .type_small()
                        .text_color(c.text_faint)
                        .border_b_1()
                        .border_color(c.line.opacity(0.))
                        .cursor_pointer()
                        .hover(move |s| s.text_color(c.text_soft))
                        .focus_visible(move |s| s.border_color(c.link))
                        .child(icon(Icon::Search).size(px(12.)).flex_none())
                        .child(div().min_w_0().truncate().child(label))
                        .child(
                            icon(if self.proof { Icon::ChevronDown } else { Icon::ChevronRight })
                                .size(px(13.))
                                .flex_none(),
                        )
                        .on_click(toggle),
                ),
            )
            .when(self.proof, |el| {
                let repo = proof.repo.as_ref().map(|repo| format!("{repo}/")).unwrap_or_default();
                let quote = div()
                    .id(self.id("quote"))
                    .test_support()
                    .type_code()
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(size::RADIUS))
                    .border_1()
                    .border_color(c.window)
                    .bg(c.window)
                    .text_color(c.text_soft)
                    .child(proof.text.trim().to_string());
                el.child(match target {
                    Some(target) => quote
                        .role(Role::Link)
                        .aria_label(format!("Ouvrir {repo}{} à la ligne {}", proof.path, proof.line))
                        .tab_index(0)
                        .cursor_pointer()
                        .hover(move |s| s.text_color(c.text))
                        .focus_visible(move |s| s.border_color(c.link))
                        .tooltip(tip(format!("Ouvrir {repo}{}", proof.path)))
                        .on_click(crate::go::go(target)),
                    None => quote,
                })
            })
    }

    fn actions(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Div {
        let is_mine = message.objective.is_none() && message.original.is_none();
        let failed = matches!(message.state, MessageState::Failed { .. });
        let is_empty = self.text.read(cx).value(cx).trim().is_empty();
        let discard = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.save(cx);
            cx.command(Command::Discard { message: this.id.clone() });
        });
        let menu = (self.open == Some(Open::Fix)).then(|| {
            let (id, close) = (self.id.clone(), cx.weak_entity());
            let menu =
                join::threads_menu(self.id("fix-in"), "Corriger dans", &message.pull, cx, move |picked, window, cx| {
                    Self::close(close.clone())(window, cx);
                    let (target, thread) = match picked {
                        join::Picked::Thread(thread) => (FixTarget::Thread { thread: thread.clone() }, thread),
                        join::Picked::New(workspace) => {
                            let thread = ThreadId::new();
                            (FixTarget::New { workspace, thread: thread.clone() }, thread)
                        }
                    };
                    let answer = cx.command_result(Command::Fix { message: id.clone(), thread: target });
                    join::follow(answer, thread, window, cx);
                });
            floating(Place::AboveRight, menu, Self::close(cx.weak_entity()))
        });
        div()
            .row()
            .gap(px(4.))
            .child(
                Button::new(self.id("send"), if failed { "Réessayer" } else { "Envoyer" })
                    .small()
                    .disabled(is_empty)
                    .tip(format!("Envoyer ce message seul  {}", keys::fixed("secondary-enter", cx)))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send(cx))),
            )
            .child(
                Button::new(self.id("discard"), if is_mine { "Supprimer" } else { "Ignorer" })
                    .quiet()
                    .small()
                    .on_click(discard),
            )
            .child(div().flex_1())
            .child(
                Button::new(self.id("shorten"), "Plus court")
                    .quiet()
                    .small()
                    .busy(self.shortens.is_some())
                    .tip("Claude garde l’idée et enlève le reste")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.shorten(cx))),
            )
            .child(
                div()
                    .relative()
                    .child(
                        Button::new(self.id("fix"), "Corriger")
                            .quiet()
                            .small()
                            .selected(self.open == Some(Open::Fix))
                            .tip("Claude corrige le code dans un fil")
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.fix(window, cx))),
                    )
                    .children(menu),
            )
    }

    fn full(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let reason = match &message.state {
            MessageState::Failed { reason } => Some(reason.clone()),
            _ => None,
        };
        div()
            .col()
            .border_1()
            .border_color(c.line_strong)
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .child(
                div()
                    .col()
                    .px(px(12.))
                    .pt(px(7.))
                    .pb(px(8.))
                    .gap(px(6.))
                    .child(self.head(message, cx))
                    .child(div().id(self.id("text")).test_support().child(self.text.clone()))
                    .children(message.proof.as_ref().map(|proof| self.proof(proof, cx).pt(px(6.)))),
            )
            .children(reason.map(|reason| {
                div()
                    .flex()
                    .gap(px(6.))
                    .px(px(12.))
                    .pb(px(8.))
                    .type_small()
                    .text_color(c.signal_text)
                    .child(icon(Icon::Warning).size(px(13.)).mt(px(2.)).flex_none())
                    .child(div().min_w_0().child(format!("Envoi échoué. {reason}")))
            }))
            .child(self.actions(message, cx).px(px(6.)).pb(px(6.)))
    }

    /// A message that asks for nothing now is one line. A click shows all its text.
    fn line(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let id = self.id.clone();
        let button = |label: &'static str, tip: Option<&'static str>, command: Command| {
            let button = Button::new(self.id("again"), label).quiet().small();
            let button = if let Some(tip) = tip { button.tip(tip) } else { button };
            button.on_click(move |_, _, cx| cx.command(command.clone()))
        };
        let action = match &message.state {
            MessageState::Draft => {
                Some(button("Ajouter", Some("Il part avec les autres messages"), Command::Include { message: id }))
            }
            MessageState::Held { .. } => {
                Some(button("Annuler", None, Command::CancelSend { pull: message.pull.clone() }))
            }
            MessageState::Sent { .. } => Some(button(
                "Reprendre",
                Some("Supprime cette review sur Gitea. Ses messages redeviennent des brouillons."),
                Command::TakeBack { message: id },
            )),
            MessageState::Discarded => Some(button("Reprendre", None, Command::Recover { message: id })),
            MessageState::Lost => Some(button("Ignorer", None, Command::Discard { message: id })),
            MessageState::Sending | MessageState::Failed { .. } => None,
        };
        let is_lost = message.state == MessageState::Lost;
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.unfolded = !this.unfolded;
            cx.notify();
        });
        div()
            .col()
            .border_1()
            .border_color(c.line)
            .rounded(px(size::RADIUS_CARD))
            .child(
                Row::new(self.id("line"))
                    .name(message.title.clone())
                    .min_h(px(34.))
                    .pl(px(12.))
                    .pr(px(4.))
                    .rounded(px(size::RADIUS_CARD))
                    .start(Dot::new(if message.aside { Tone::Faint } else { message_tone(message.kind) }))
                    .child(div().flex_none().text_color(c.text_soft).child(kind_label(message.kind)))
                    .child(div().fill().truncate().text_color(c.text_faint).child(message.title.clone()))
                    .end(
                        div()
                            .row()
                            .flex_none()
                            .gap(px(6.))
                            .type_small()
                            .text_color(c.text_faint)
                            .when(message.state == MessageState::Sending, |el| el.child(Waves::new()))
                            .child(message_state(message))
                            .children(action),
                    )
                    .on_click(toggle),
            )
            .when(self.unfolded, |el| {
                el.child(
                    div()
                        .col()
                        .gap(px(8.))
                        .px(px(12.))
                        .pb(px(10.))
                        .when(is_lost, |el| {
                            let place = format!("{}, ligne {}", message.anchor.path, message.anchor.line);
                            el.child(div().type_small().text_color(c.text_faint).child(place)).child(
                                div()
                                    .type_code()
                                    .px(px(10.))
                                    .py(px(5.))
                                    .rounded(px(size::RADIUS))
                                    .bg(c.window)
                                    .text_color(c.text_soft)
                                    .child(message.anchor.text.trim().to_string()),
                            )
                        })
                        .child(div().type_message().text_color(c.text_soft).child(message.text.clone())),
                )
            })
    }
}

/// The file that proves the message: in the diff of the pull request, or in another repository.
fn proof_target(proof: &Proof, pull: &PullId, cx: &App) -> Option<Target> {
    let replica = cx.replica();
    let (path, line) = (proof.path.clone(), Some(proof.line));
    let repo = match &proof.repo {
        Some(name) => replica.repos.values().find(|repo| repo.name == *name)?.id.clone(),
        None => replica.pulls.get(pull)?.repo.clone()?,
    };
    Some(Target::File { repo, path, line })
}

impl Focusable for Card {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(message) = self.message(cx).cloned() else { return div() };
        let is_open = message.state.is_editable() && !message.aside && message.state != MessageState::Lost;
        let content = if is_open { self.full(&message, cx) } else { self.line(&message, cx) };
        div().capture_key_down(cx.listener(Self::key_down)).child(content)
    }
}
