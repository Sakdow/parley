//! What people wrote on a pull request, as the forge gives it. The user answers each discussion here.

use super::act;
use crate::{
    client::{Ask as _, Connection, News},
    go::{self, Target},
    keys, words,
};
use gpui_kit::component::input::TextareaState;
use protocol::{
    Command, Live, PullId, Query, Refusal, Remark, Reply, Talk, TalkPlace, Timestamp, Verdict, replica::Touch,
};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use ui::prelude::*;

/// A shorter wait shows nothing, so the list does not blink.
const PATIENCE: Duration = Duration::from_millis(300);

enum Load {
    Started,
    Slow,
    Ready(Vec<Talk>),
    Failed(String),
}

/// A text that the user writes under a discussion. `place` is `None` for the conversation.
struct Answer {
    place: Option<TalkPlace>,
    input: Entity<TextareaState>,
    sending: bool,
    error: Option<String>,
}

impl Answer {
    fn new(place: Option<TalkPlace>, hint: &'static str, window: &mut Window, cx: &mut Context<Talks>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 12).placeholder(hint));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        Self { place, input, sending: false, error: None }
    }

    fn text(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_string()
    }
}

/// The list of discussions changed.
pub struct Heard;

pub struct Talks {
    pull: PullId,
    load: Load,
    /// The date and the count of remarks of the pull request at the last reading. A change reads again.
    seen: Option<(Timestamp, u32, Option<Timestamp>)>,
    comment: Answer,
    /// The answers that the user opened under the discussions of the diff.
    replies: Vec<Answer>,
    /// The resolved discussions that the user opened.
    unfolded: HashSet<TalkPlace>,
    /// The code of each place, once the diff is here. `None` for a line that the diff does not have.
    code: HashMap<TalkPlace, Option<ExcerptLine>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Heard> for Talks {}

impl Talks {
    pub fn new(pull: PullId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let subscriptions =
                vec![cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => this.read(cx),
                    News::Connection if cx.client().read(cx).connection == Connection::Lost => this.cut(cx),
                    News::Touch(Touch::Pull(pull)) if *pull == this.pull => this.moved(cx),
                    News::Live(live) => {
                        if let Live::Answered { pull, place, result } = &**live
                            && *pull == this.pull
                        {
                            this.answered(place, result, window, cx);
                        }
                    }
                    _ => {}
                })];
            let comment = Answer::new(None, "Comment on the PR", window, cx);
            let mut this = Self {
                pull,
                load: Load::Started,
                seen: None,
                comment,
                replies: Vec::new(),
                unfolded: HashSet::new(),
                code: HashMap::new(),
                _subscriptions: subscriptions,
            };
            this.moved(cx);
            this
        })
    }

    /// The forge polls the pull request. A new remark changes its date or its count. A review that the user sends
    /// is on the forge at once, without a poll.
    fn moved(&mut self, cx: &mut Context<Self>) {
        let pulls = &cx.replica().pulls;
        let seen = pulls.get(&self.pull).map(|pull| (pull.updated_at, pull.remarks, pull.review.sent_at));
        // The forge answers again, so a reading that failed can pass.
        if seen.is_some() && (seen != self.seen || matches!(self.load, Load::Failed(_))) {
            self.seen = seen;
            self.read(cx);
        }
    }

    /// The list on the screen stays while the new one comes.
    fn read(&mut self, cx: &mut Context<Self>) {
        let talks = cx.ask(Query::Talks { pull: self.pull.clone() });
        if !matches!(self.load, Load::Ready(_)) {
            self.load = Load::Started;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(PATIENCE).await;
                let _ = this.update(cx, |this, cx| {
                    if matches!(this.load, Load::Started) {
                        this.load = Load::Slow;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.spawn(async move |this, cx| {
            let answer = talks.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Talks(talks)) => {
                        this.load = Load::Ready(talks);
                        cx.emit(Heard);
                    }
                    Ok(_) => {}
                    Err(_) if matches!(this.load, Load::Ready(_)) => {}
                    Err(refusal) => this.load = Load::Failed(words::refusal_line(&refusal)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The user wrote an answer that is not on the forge.
    pub fn is_written(&self, cx: &App) -> bool {
        self.replies.iter().chain([&self.comment]).any(|answer| answer.sending || !answer.text(cx).is_empty())
    }

    /// The discussions, once the forge gave them.
    pub fn all(&self) -> &[Talk] {
        match &self.load {
            Load::Ready(talks) => talks,
            _ => &[],
        }
    }

    /// The discussions that the user did not answer.
    pub fn waiting(&self) -> usize {
        self.all().iter().filter(|talk| talk.waits).count()
    }

    pub fn set_code(&mut self, code: HashMap<TalkPlace, Option<ExcerptLine>>) {
        self.code = code;
    }

    /// One discussion, by the id of its first remark, under its line in the diff.
    pub fn note(&self, id: u64, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = |talk: &Talk| talk.remarks.first().is_some_and(|remark| remark.id == id);
        let (index, talk) = self.all().iter().enumerate().find(|(_, talk)| at(talk))?;
        Some(self.talk(index, talk, false, window, cx))
    }

    fn answer(&mut self, place: &Option<TalkPlace>) -> Option<&mut Answer> {
        match place {
            None => Some(&mut self.comment),
            Some(_) => self.replies.iter_mut().find(|answer| answer.place == *place),
        }
    }

    fn send(&mut self, place: Option<TalkPlace>, cx: &mut Context<Self>) {
        let pull = self.pull.clone();
        let Some(answer) = self.answer(&place) else { return };
        let text = answer.text(cx);
        if text.is_empty() || answer.sending {
            return;
        }
        (answer.sending, answer.error) = (true, None);
        let sent = cx.attempt(Command::AnswerTalk { pull, place: place.clone(), text });
        cx.spawn(async move |this, cx| {
            if let Err(refusal) = sent.await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(answer) = this.answer(&place).filter(|answer| answer.sending) {
                        (answer.sending, answer.error) = (false, Some(words::refusal_line(&refusal)));
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    /// Every window that shows the pull request reads it again. Only the one that sent clears its text.
    fn answered(
        &mut self,
        place: &Option<TalkPlace>,
        result: &Result<(), Refusal>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(answer) = self.answer(place)
            && answer.sending
        {
            answer.sending = false;
            match result {
                Ok(()) => {
                    let text = answer.text(cx);
                    answer.input.update(cx, |input, cx| input.set_value("", window, cx));
                    self.replies.retain(|answer| answer.place != *place || place.is_none());
                    self.note_answer(place, text, cx);
                }
                Err(refusal) => answer.error = Some(words::refusal_line(refusal)),
            }
        }
        self.read(cx);
    }

    /// The answer is on the forge, so it shows before the next reading, which can fail.
    fn note_answer(&mut self, place: &Option<TalkPlace>, body: String, cx: &mut Context<Self>) {
        let at = cx.now();
        let Load::Ready(talks) = &mut self.load else { return };
        let author = talks.iter().flat_map(|talk| &talk.remarks).find(|remark| remark.mine);
        let author = author.map_or_else(|| "you".into(), |remark| remark.author.clone());
        let id = at.0.unsigned_abs();
        let remark = Remark { id, author, body, at, url: String::new(), verdict: None, mine: true };
        for talk in talks.iter_mut().filter(|talk| talk.place == *place) {
            talk.waits = false;
        }
        match talks.iter_mut().find(|talk| place.is_some() && talk.place == *place) {
            Some(talk) => talk.remarks.push(remark),
            None => talks.push(Talk { place: place.clone(), remarks: vec![remark], resolved: false, waits: false }),
        }
        cx.emit(Heard);
    }

    /// The engine stopped before it said where the answers are. They can be on the forge already.
    fn cut(&mut self, cx: &mut Context<Self>) {
        for answer in self.replies.iter_mut().chain([&mut self.comment]).filter(|answer| answer.sending) {
            (answer.sending, answer.error) = (false, Some("No answer from Gitea. Look for it above first.".into()));
        }
        cx.notify();
    }

    fn open_reply(&mut self, place: TalkPlace, window: &mut Window, cx: &mut Context<Self>) {
        let place = Some(place);
        if self.answer(&place).is_none() {
            let answer = Answer::new(place.clone(), "Reply on this line", window, cx);
            self.replies.push(answer);
        }
        if let Some(answer) = self.answer(&place) {
            answer.input.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// The conversation has no threads. The answer names the person.
    fn reply_to(&mut self, author: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.comment.input.read(cx).value();
        let mention = format!("@{author} ");
        let text = if text.starts_with(&mention) { text.to_string() } else { format!("{mention}{text}") };
        write_text(&self.comment.input, text, window, cx);
        self.comment.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn key_down(&mut self, place: &Option<TalkPlace>, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let empty = self.answer(place).is_none_or(|answer| answer.text(cx).is_empty());
        match event.keystroke.key.as_str() {
            "enter" if event.keystroke.modifiers.secondary(cx) => self.send(place.clone(), cx),
            "escape" if place.is_some() && empty => {
                self.replies.retain(|answer| answer.place != *place);
                cx.notify();
            }
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for Talks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.talks").entered();
        let waiting = self.waiting();
        let waiting = (waiting > 0).then(|| {
            let text = format!("{waiting} to answer");
            waits_label(text.clone(), cx).id("talks-waiting").test_support().aria_label(text)
        });
        let title = subject_section("Discussion", waiting, cx);
        let ready = matches!(self.load, Load::Ready(_));
        let body: Vec<AnyElement> = match &self.load {
            Load::Started => Vec::new(),
            Load::Slow => vec![discussion_waits(cx).into_any_element()],
            Load::Failed(reason) => {
                let again = Button::new("talks-retry", "Retry")
                    .before(Icon::Refresh)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.read(cx)));
                let card = NowCard::new("talks-failed", "The discussion did not load").detail(reason.clone());
                vec![round_space().into_any_element(), card.small().child(again).into_any_element()]
            }
            Load::Ready(talks) => {
                talks.iter().enumerate().map(|(index, talk)| self.talk(index, talk, true, window, cx)).collect()
            }
        };
        let writer = ready.then(|| action_line(self.writer(None, window, cx)));
        div().id("talks").test_support().col().child(title).children(body).children(writer)
    }
}

impl Talks {
    /// `with_place` is false under the line itself.
    fn talk(&self, index: usize, talk: &Talk, with_place: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((first, answers)) = talk.remarks.split_first() else { return gpui_kit::Empty.into_any_element() };
        let folded = talk.resolved && talk.place.as_ref().is_some_and(|place| !self.unfolded.contains(place));
        let head = said(("talk", index), first, cx).waits(talk.waits);
        let head = match talk.place.clone().filter(|_| with_place) {
            Some(place) => {
                let name = format!("{}:{}", words::file_name(&place.path), place.line);
                let target = Target::Pull { pull: self.pull.clone(), path: Some(place.path), line: Some(place.line) };
                head.place(name, go::go(target))
            }
            None => head,
        };
        let head = match self.fold(index, talk, folded, cx) {
            Some(fold) => head.action(fold),
            None => head,
        };
        let url = first.url.clone();
        let head = match url.is_empty() {
            true => head,
            false => head.action(
                Button::icon(("talk-open", index), Icon::External, "Open in Gitea")
                    .small()
                    .quiet()
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            ),
        };
        if folded {
            return head.into_any_element();
        }
        let line = talk.place.as_ref().filter(|_| with_place).and_then(|place| self.code.get(place));
        let line = line.and_then(|line| match line {
            Some(line) if line.text.trim().is_empty() => None,
            Some(line) => Some(discussion_code(line, cx)),
            None => Some(discussion_note("This line changed since", cx)),
        });
        let answers = answers.iter().map(|remark| said(("answer", remark.id as usize), remark, cx).answer());
        head.children(line)
            .children(body(first, cx))
            .children(answers.zip(&talk.remarks[1..]).map(|(head, remark)| head.children(body(remark, cx))))
            .children(self.reply(index, talk, first, window, cx))
            .into_any_element()
    }

    /// A resolved discussion stays on one line until the user opens it.
    fn fold(&self, index: usize, talk: &Talk, folded: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let place = talk.place.clone().filter(|_| talk.resolved)?;
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if !this.unfolded.remove(&place) {
                this.unfolded.insert(place.clone());
            }
            cx.notify();
        });
        let name = if folded { "Resolved, show" } else { "Resolved, hide" };
        Some(text_action(("talk-fold", index), name, toggle, cx).into_any_element())
    }

    /// The conversation has no threads, so an answer there names the person in the comment on the pull request.
    fn reply(
        &self,
        index: usize,
        talk: &Talk,
        first: &Remark,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(place) = talk.place.clone() else {
            let author = first.author.clone();
            let reply = cx.listener(move |this, _: &ClickEvent, window, cx| this.reply_to(&author, window, cx));
            let link = (!first.mine).then(|| action_line(text_action(("talk-reply", index), "Reply", reply, cx)));
            return link.map(IntoElement::into_any_element);
        };
        let open = Some(place.clone());
        if self.replies.iter().any(|answer| answer.place == open) {
            return Some(action_line(self.writer(open, window, cx)).into_any_element());
        }
        let reply = cx.listener(move |this, _: &ClickEvent, window, cx| this.open_reply(place.clone(), window, cx));
        let link = action_line(text_action(("talk-answer", index), "Reply", reply, cx));
        (!talk.resolved).then(|| link.into_any_element())
    }

    /// Where the user writes. Ctrl Enter sends it.
    fn writer(&self, place: Option<TalkPlace>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let answer = match &place {
            None => &self.comment,
            Some(_) => self.replies.iter().find(|answer| answer.place == place).unwrap_or(&self.comment),
        };
        let (id, label, name) = match place {
            None => ("comment", "Comment", "Comment on the PR"),
            Some(_) => ("send-answer", "Send", "Reply on this line"),
        };
        let (keys, send) = (place.clone(), place.clone());
        let is_empty = answer.text(cx).is_empty();
        let mut actions = Vec::new();
        if let Some(place) = place.clone() {
            let cancel = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.replies.retain(|answer| answer.place.as_ref() != Some(&place));
                cx.notify();
            });
            actions.push(Button::new("drop-answer", "Cancel").quiet().on_click(cancel).into_any_element());
        }
        let button = Button::new(id, label)
            .key(keys::fixed("secondary-enter", cx))
            .disabled(is_empty)
            .busy(answer.sending)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.send(send.clone(), cx)));
        actions.push(button.into_any_element());
        let foot = (place.is_some() || !is_empty || answer.error.is_some()).then(|| match &answer.error {
            Some(error) => write_foot(error.clone(), true, actions, cx),
            None => write_foot("Goes to Gitea at once", false, actions, cx),
        });
        let focused = answer.input.focus_handle(cx).is_focused(window);
        write_box(field_area(&answer.input, name), focused, foot, cx)
            .id(if place.is_some() { "write-answer" } else { "write-comment" })
            .test_support()
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| this.key_down(&keys, event, cx)))
    }
}

/// Who wrote, what the review decided, and when.
fn said(id: impl Into<ElementId>, remark: &Remark, cx: &App) -> Discussion {
    let c = cx.colors();
    let verdict = remark.verdict.map(|verdict| match verdict {
        Verdict::Approve => (Icon::Check, c.added, "approved".into()),
        Verdict::RequestChanges => (Icon::Halt, c.removed, "asked for changes".into()),
        Verdict::Comment => (Icon::Message, c.text_soft, "commented".into()),
    });
    let at = words::ago(cx.now(), remark.at, cx.zone());
    let name = if remark.mine { "You".to_string() } else { act::name(&remark.author) };
    Discussion::new(id, remark.author.clone(), at).name(name).verdict(verdict)
}

fn body(remark: &Remark, cx: &App) -> Option<AnyElement> {
    let text = remark.body.trim().to_string();
    let label = format!("{} wrote: {text}", remark.author);
    let id = remark.id as usize;
    (!text.is_empty()).then(|| {
        discussion_text(markdown_message(("remark-body", id), text, cx))
            .id(("remark", id))
            .test_support()
            .aria_label(label)
            .into_any_element()
    })
}
