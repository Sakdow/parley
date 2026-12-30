//! A comment of the review: one line while it is folded, then its code, its text, its proof and the choice of the user.

use super::{
    OpenMenu, join,
    kind::{kind_mark, kind_name, kinds, place, under},
    text::{LiveText, Save},
    writing::attachment_of,
};
use crate::{
    client::Ask as _,
    go::{self, Attach, Close, Go, Target, Then},
    words,
};
use protocol::{
    Answer, Command, Decision, DecisionKind, FixTarget, MessageId, MessagePlace, MessageState, Proof, Proven, PullId,
    ReviewMessage, ReviewPhase, ThreadId,
};
use ui::prelude::*;

/// What the user does with the comment. The panel does it, because it moves to the next one.
pub enum Act {
    Toggle,
    /// Shows its line in the file.
    Show,
    Keep,
    /// Leaves it out, or puts it back.
    Leave,
    /// The keyboard goes back to the list.
    Rest,
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Kind,
    Fix,
    More,
}

pub struct Card {
    id: MessageId,
    text: Entity<LiveText>,
    menu: OpenMenu<Shown>,
    proof: bool,
    /// The request to fix the code is on its way.
    fixing: bool,
    /// The text that Claude makes shorter. The button waits until it changes.
    shortens: Option<String>,
    open: bool,
    /// The lines around the comment, in the list. The diff shows them itself.
    code: Option<Vec<ExcerptLine>>,
    _text: Subscription,
}

impl EventEmitter<Act> for Card {}

impl Card {
    pub fn new(id: MessageId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let text = cx.replica().messages.get(&id).map(|message| message.text.clone()).unwrap_or_default();
        cx.new(|cx| {
            let text = LiveText::new("Text of the comment", &text, "Write the comment", window, cx);
            Self {
                _text: cx.subscribe(&text, |this: &mut Self, _, Save(text), cx| {
                    cx.command(Command::EditMessage { message: this.id.clone(), text: Some(text.clone()), kind: None });
                }),
                id,
                text,
                menu: OpenMenu::new(cx),
                proof: false,
                fixing: false,
                shortens: None,
                open: false,
                code: None,
            }
        })
    }

    /// How the owner shows it. It draws the card again itself, so this tells nobody.
    pub fn show(&mut self, open: bool, code: Option<Vec<ExcerptLine>>) {
        (self.open, self.code) = (open, code);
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

    pub fn is_written(&self, cx: &App) -> bool {
        self.text.read(cx).is_written(cx)
    }

    fn message<'a>(&self, cx: &'a App) -> Option<&'a ReviewMessage> {
        cx.replica().messages.get(&self.id)
    }

    fn act(&mut self, act: Act, cx: &mut Context<Self>) {
        self.save(cx);
        cx.emit(act);
    }

    fn does(cx: &mut Context<Self>, act: fn() -> Act) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &ClickEvent, _, cx| this.act(act(), cx))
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
        let pull = self.message(cx).and_then(|message| cx.replica().pulls.get(&message.pull));
        match pull.and_then(|pull| pull.review.joined.clone()) {
            Some(thread) => self.fix_in(FixTarget::Joined, thread, window, cx),
            None => self.toggle(Shown::Fix, window, cx),
        }
    }

    /// Opens the thread when the engine accepts the request.
    fn fix_in(&mut self, target: FixTarget, thread: ThreadId, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.fixing, true) {
            return;
        }
        let answer = cx.command_result(Command::Fix { message: self.id.clone(), thread: target });
        cx.spawn_in(window, async move |this, cx| {
            let started = answer.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.fixing = false;
                cx.notify();
                if started {
                    window.dispatch_action(Box::new(Go(Target::Thread(thread))), cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The comment goes in the box of the conversation, with its line.
    fn ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        let Some(message) = self.message(cx) else { return };
        if let Some(attachment) = attachment_of(&message.pull, &message.anchor, Some(message.id.clone()), cx) {
            window.dispatch_action(Box::new(Attach(attachment)), cx);
        }
    }

    /// The engine forgets a comment that the user wrote. Undo writes it again.
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
        let Some(message) = self.message(cx).cloned() else { return };
        cx.command(Command::DeleteMessage { message: message.id });
        let ReviewMessage { pull, anchor, kind, text, .. } = message;
        let again = Then::send(Command::AddMessage { pull, anchor, kind, text });
        go::tell("Comment deleted", Some(("Undo", again)), window, cx);
    }

    fn toggle(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.menu.toggle(shown, window, cx);
        cx.notify();
    }

    fn floating(&self, shown: Shown, place: Place, menu: Menu, cx: &mut Context<Self>) -> Option<AnyElement> {
        let this = cx.weak_entity();
        self.menu.is(&shown).then(|| {
            floating(place, menu, move |window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.menu.close(window, cx);
                    cx.notify();
                });
            })
            .into_any_element()
        })
    }

    /// Runs the choice of a menu once the menu is closed.
    fn choice(
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.menu.close(window, cx);
            act(this, window, cx);
            cx.notify();
        })
    }

    fn id(&self, part: &str) -> SharedString {
        format!("{part}-{}", self.id).into()
    }

    /// Where the comment goes, in few words.
    fn state(&self, message: &ReviewMessage, at: MessagePlace, left: bool, cx: &App) -> &'static str {
        match (&message.state, at) {
            (MessageState::Failed { .. }, _) => "Not sent",
            (MessageState::Sending, _) => "Leaves now",
            (_, MessagePlace::Sent) => "Sent",
            (_, MessagePlace::Out | MessagePlace::Unread) if left => "Not sent",
            _ if cx.replica().fix_of(&message.id).is_some() => "Claude fixes it",
            (_, MessagePlace::Out) => "Left out",
            (_, MessagePlace::Goes) => "Goes",
            (_, MessagePlace::Gone) => "Line gone",
            (_, MessagePlace::TakenBack) => "Claude takes it back",
            (_, MessagePlace::Unread) => "",
        }
    }

    fn row(&self, message: &ReviewMessage, at: MessagePlace, left: bool, cx: &mut Context<Self>) -> AnyElement {
        let (glyph, hue) = kind_mark(message.kind, cx);
        let out = at == MessagePlace::Out;
        let hue = if out { cx.colors().text_faint } else { hue };
        RemarkRow::new(self.id("line"), (glyph, hue), message.title.clone())
            .place(place(&message.anchor))
            .state(self.state(message, at, left, cx))
            .waits(!left && matches!(at, MessagePlace::Unread | MessagePlace::TakenBack))
            .out(out)
            .on_click(Self::does(cx, || Act::Toggle))
            .into_any_element()
    }

    fn kind(&self, message: &ReviewMessage, still: bool, cx: &mut Context<Self>) -> AnyElement {
        let mark = kind_mark(message.kind, cx);
        if still {
            return remark_kind_still(mark, kind_name(message.kind)).into_any_element();
        }
        let this = cx.weak_entity();
        let menu = kinds(
            self.id("kinds"),
            message.kind,
            self.menu.focus(),
            move |kind, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.menu.close(window, cx);
                    cx.command(Command::EditMessage { message: this.id.clone(), text: None, kind: Some(kind) });
                    cx.notify();
                });
            },
            cx,
        );
        let menu = self.floating(Shown::Kind, Place::Below, menu, cx);
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle(Shown::Kind, window, cx));
        with_menu(remark_kind(self.id("kind"), mark, kind_name(message.kind), toggle, cx), menu).into_any_element()
    }

    /// The text of Claude comes back over the one of the user.
    fn edited(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let is_edited = message.original.as_ref().is_some_and(|original| *original != self.text.read(cx).value(cx));
        let reset = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.save(cx);
            cx.command(Command::ResetMessage { message: this.id.clone() });
        });
        is_edited.then(|| {
            let reset = text_action(self.id("reset"), "Restore Claude’s text", reset, cx);
            remark_note("Edited.", Some(reset), cx).into_any_element()
        })
    }

    fn proof(&self, proof: &Proof, message: &ReviewMessage, cx: &mut Context<Self>) -> AnyElement {
        let (text, mark) = match proof.proven {
            Proven::Reproduced => ("Reproduced", (Icon::Check, Tone::Good)),
            Proven::Checked => ("Checked with a command", (Icon::Check, Tone::Good)),
            Proven::Read => ("Read in the code", (Icon::Eye, Tone::Plain)),
            Proven::Unconfirmed => ("Not confirmed", (Icon::Ask, Tone::Plain)),
        };
        let repo = proof.repo.as_ref().map(|repo| format!("{repo}/")).unwrap_or_default();
        let file = format!("{repo}{}:{}", words::file_name(&proof.path), proof.line);
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.proof = !this.proof;
            cx.notify();
        });
        RemarkProof::new(self.id("proof"), text, self.proof)
            .mark(mark)
            .says(proof.ran.trim().to_string())
            .code(file, proof.text.trim().to_string())
            .on_toggle(toggle)
            .on_open(proof_target(proof, &message.pull, cx).map(go::go))
            .into_any_element()
    }

    /// Claude asks to remove its point, or to change the text that the user wrote.
    fn offer(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let replica = cx.replica();
        let answer = |decision: &Decision, answer: Answer| {
            let command = Command::Decide { decision: decision.id.clone(), answer };
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(command.clone())
        };
        let allow = Answer::Allow { always: false };
        let deny = Answer::Deny { reason: None };
        if let Some(decision) = replica.rewrite_of(&message.id)
            && let DecisionKind::Rewrite { text, reason, .. } = &decision.kind
        {
            let title = match reason.trim() {
                "" => "Claude has another text".to_string(),
                reason => format!("Claude has another text. {reason}"),
            };
            let yes = Button::new(self.id("replace"), "Replace").on_click(answer(decision, allow));
            let no = Button::new(self.id("keep-mine"), "Keep mine").quiet().on_click(answer(decision, deny));
            let actions = [yes.into_any_element(), no.into_any_element()];
            return Some(remark_offer(self.id("rewrite"), title, text.clone(), false, actions, cx));
        }
        let decision = replica.withdraw_of(&message.id)?;
        let DecisionKind::Withdraw { reason, .. } = &decision.kind else { return None };
        let title = format!("Claude takes this one back. {reason}").trim().to_string();
        let yes = Button::new(self.id("remove"), "Remove").on_click(answer(decision, allow));
        let no = Button::new(self.id("keep-point"), "Keep").quiet().on_click(Self::does(cx, || Act::Keep));
        let actions = [no.into_any_element(), yes.into_any_element()];
        Some(remark_offer(self.id("withdraw"), title, "", true, actions, cx))
    }

    /// Why it stays here, or why the forge refused it.
    fn wrong(message: &ReviewMessage) -> Option<String> {
        match &message.state {
            MessageState::Lost => Some("The last push removed this line, so the comment stays here.".into()),
            MessageState::Failed { reason } => Some(format!("Gitea refused it. {reason}")),
            _ => None,
        }
    }

    fn choices(
        &self,
        card: RemarkCard,
        message: &ReviewMessage,
        at: MessagePlace,
        cx: &mut Context<Self>,
    ) -> RemarkCard {
        let out = at == MessagePlace::Out;
        let keep = Button::new(self.id("keep"), if at == MessagePlace::Goes { "Next" } else { "Keep" });
        let leave = Button::new(self.id("discard"), if out { "Put back" } else { "Leave out" });
        let leave = leave.quiet().key("X").on_click(Self::does(cx, || Act::Leave));
        let card = match at {
            MessagePlace::Gone => card.action(leave),
            _ => card
                .action(keep.key("Y").on_click(Self::does(cx, || Act::Keep)))
                .action(leave)
                .action(self.fix_button(message, cx)),
        };
        card.more(self.more(message, out, cx))
    }

    fn fix_button(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> AnyElement {
        if let Some(thread) = cx.replica().fix_of(&message.id) {
            let open = go::go(Target::Thread(thread.clone()));
            return Button::new(self.id("fix"), "Open the fix").quiet().on_click(open).into_any_element();
        }
        let menu = self.menu.is(&Shown::Fix).then(|| self.fix_menu(message, cx));
        let menu = menu.and_then(|menu| self.floating(Shown::Fix, Place::Above, menu, cx));
        let button = Button::new(self.id("fix"), "Fix")
            .quiet()
            .selected(self.menu.is(&Shown::Fix))
            .busy(self.fixing)
            .tip("Claude fixes the code in a thread")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.fix(window, cx)));
        with_menu(button, menu).into_any_element()
    }

    fn fix_menu(&self, message: &ReviewMessage, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let menu = join::threads_menu(self.id("fix-in"), "Fix in", &message.pull, cx, move |picked, window, cx| {
            let _ = this.update(cx, |this, cx| {
                this.menu.close(window, cx);
                let (target, thread) = match picked {
                    join::Picked::Thread(thread) => (FixTarget::Thread { thread: thread.clone() }, thread),
                    join::Picked::New(workspace) => {
                        let thread = ThreadId::new();
                        (FixTarget::New { workspace, thread: thread.clone() }, thread)
                    }
                };
                this.fix_in(target, thread, window, cx);
            });
        });
        menu.keyboard(self.menu.focus())
    }

    fn more(&self, message: &ReviewMessage, out: bool, cx: &mut Context<Self>) -> AnyElement {
        let button = Button::icon(self.id("more"), Icon::More, "More on this comment")
            .busy(self.shortens.is_some())
            .selected(self.menu.is(&Shown::More))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.toggle(Shown::More, window, cx)));
        let menu = Menu::new(self.id("more-menu")).width(230.).keyboard(self.menu.focus());
        let menu = menu.item("Open the file", Self::choice(cx, |this, _, cx| this.act(Act::Show, cx))).icon(Icon::File);
        let has_repo = cx.replica().pulls.get(&message.pull).is_some_and(|pull| pull.repo.is_some());
        let menu = match has_repo {
            true => menu.item("Ask Claude", Self::choice(cx, Self::ask)).icon(Icon::Message),
            false => menu,
        };
        let menu = match out {
            true => menu,
            false => menu
                .item("Shorten", Self::choice(cx, |this, _, cx| this.shorten(cx)))
                .icon(Icon::Shrink)
                .detail("Claude keeps the point, cuts the rest"),
        };
        let menu = match message.original.is_none() {
            true => menu.item("Delete", Self::choice(cx, Self::delete)).icon(Icon::Trash).apart(),
            false => menu,
        };
        let menu = self.floating(Shown::More, Place::AboveRight, menu, cx);
        with_menu(button, menu).into_any_element()
    }

    fn full(&self, message: &ReviewMessage, at: MessagePlace, left: bool, cx: &mut Context<Self>) -> AnyElement {
        let (_, hue) = kind_mark(message.kind, cx);
        let locked = left || matches!(message.state, MessageState::Held { .. } | MessageState::Sending);
        let edits = !locked && message.state.is_editable();
        let card = RemarkCard::new(self.id("card"), message.title.clone(), hue)
            .on_fold(Self::does(cx, || Act::Toggle))
            .kind(self.kind(message, !edits, cx))
            .state(self.state(message, at, left, cx))
            .title(if message.original.is_some() { message.title.clone() } else { String::new() });
        let card = match self.code.clone() {
            Some(code) => card.place(place(&message.anchor), Self::does(cx, || Act::Show)).code(code),
            None => card,
        };
        let text = match edits {
            true => remark_text(self.text.clone()).id(self.id("text")).test_support().into_any_element(),
            false => remark_text(message.text.clone()).into_any_element(),
        };
        let card = card
            .child(text)
            .children(edits.then(|| self.edited(message, cx)).flatten())
            .children(self.offer(message, cx))
            .children(message.proof.as_ref().map(|proof| self.proof(proof, message, cx)))
            .children(Self::wrong(message).map(|wrong| remark_wrong(wrong, cx)));
        let command = |id: &str, label: &'static str, command: Command| {
            Button::new(self.id(id), label).on_click(move |_, _, cx| cx.command(command.clone()))
        };
        let card = match at {
            MessagePlace::TakenBack => card,
            MessagePlace::Sent => {
                let take = command("again", "Take back", Command::TakeBack { message: message.id.clone() });
                card.action(take.quiet().tip("Deletes this review on Gitea. Its comments come back here."))
            }
            MessagePlace::Out | MessagePlace::Unread if left => {
                card.action(Button::new(self.id("send-late"), "Send to Gitea").on_click(Self::does(cx, || Act::Keep)))
            }
            _ if locked => card,
            _ => self.choices(card, message, at, cx),
        };
        card.into_any_element()
    }

    /// Ctrl Enter in the text keeps the comment and opens the next one.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key == "enter" && modifiers.secondary(cx) && !modifiers.shift {
            self.act(Act::Keep, cx);
            cx.stop_propagation();
        }
    }

    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if !self.menu.close(window, cx) {
            self.act(Act::Rest, cx);
        }
        cx.notify();
    }
}

/// The file that proves the comment: in the diff of the pull request, or in another repository.
fn proof_target(proof: &Proof, pull: &PullId, cx: &App) -> Option<Target> {
    let replica = cx.replica();
    let (path, line) = (proof.path.clone(), Some(proof.line));
    let repo = match &proof.repo {
        Some(name) => replica.repos.values().find(|repo| repo.name == *name)?.id.clone(),
        None => replica.pulls.get(pull)?.repo.clone()?,
    };
    Some(Target::File { repo, path, line })
}

/// A comment as it left, or as it stays, in the check before the send.
pub fn send_row(message: &ReviewMessage, goes: bool, cx: &App) -> SendRow {
    let (glyph, hue) = kind_mark(message.kind, cx);
    let id = message.id.as_str().to_string();
    SendRow::new(id, (glyph, hue), message.title.clone(), under(message), goes).place(place(&message.anchor))
}

impl Focusable for Card {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(message) = self.message(cx).cloned() else { return plain_rows(None::<Div>) };
        let replica = cx.replica();
        let at = replica.place_of(&message);
        let left = replica.pulls.get(&message.pull).is_some_and(|pull| pull.phase() == ReviewPhase::Sent);
        let content = match self.open {
            true => self.full(&message, at, left, cx),
            false => self.row(&message, at, left, cx),
        };
        plain_rows([content]).on_action(cx.listener(Self::close)).capture_key_down(cx.listener(Self::key_down))
    }
}
