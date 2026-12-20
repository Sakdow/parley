//! What people wrote on a pull request, as the forge gives it. The user answers each discussion here.

use crate::{
    client::{Ask as _, News},
    go::{self, Target},
    keys, words,
};
use gpui_kit::{TestSupportExt as _, accesskit::Role, component::input::TextareaState};
use protocol::{
    Command, Live, PullId, Query, Refusal, Remark, Reply, Talk, TalkPlace, Timestamp, Verdict, replica::Touch,
};
use std::{collections::HashSet, time::Duration};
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
    seen: Option<(Timestamp, u32)>,
    comment: Answer,
    /// The answers that the user opened under the discussions of the diff.
    replies: Vec<Answer>,
    /// The resolved discussions that the user opened.
    unfolded: HashSet<TalkPlace>,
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
            let comment = Answer::new(None, "Écrire un commentaire sur la PR", window, cx);
            let mut this = Self {
                pull,
                load: Load::Started,
                seen: None,
                comment,
                replies: Vec::new(),
                unfolded: HashSet::new(),
                _subscriptions: subscriptions,
            };
            this.moved(cx);
            this
        })
    }

    /// The forge polls the pull request. A new remark changes its date or its count.
    fn moved(&mut self, cx: &mut Context<Self>) {
        let seen = cx.replica().pulls.get(&self.pull).map(|pull| (pull.updated_at, pull.remarks));
        if seen.is_some() && seen != self.seen {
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

    /// The discussions, once the forge gave them.
    pub fn all(&self) -> &[Talk] {
        match &self.load {
            Load::Ready(talks) => talks,
            _ => &[],
        }
    }

    /// One discussion, by the id of its first remark, for a list that shows its place another way.
    pub fn note(&mut self, id: u64, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = |talk: &Talk| talk.remarks.first().is_some_and(|remark| remark.id == id);
        let (index, talk) = self.all().iter().enumerate().find(|(_, talk)| at(talk)).map(|(i, t)| (i, t.clone()))?;
        Some(match &talk.place {
            Some(place) => self.line(index, place, &talk, false, cx),
            None => self.talk(index, &talk, cx),
        })
    }

    /// Where the user writes on the pull request, outside the code.
    pub fn composer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.writer(None, cx).into_any_element()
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
                    if let Some(answer) = this.answer(&place) {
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
                    answer.input.update(cx, |input, cx| input.set_value("", window, cx));
                    self.replies.retain(|answer| answer.place != *place || place.is_none());
                }
                Err(refusal) => answer.error = Some(words::refusal_line(refusal)),
            }
        }
        self.read(cx);
    }

    fn open_reply(&mut self, place: TalkPlace, window: &mut Window, cx: &mut Context<Self>) {
        let place = Some(place);
        if self.answer(&place).is_none() {
            let answer = Answer::new(place.clone(), "Répondre sur cette ligne", window, cx);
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
        self.comment.input.update(cx, |input, cx| {
            input.set_value(text.clone(), window, cx);
            input.set_selected_range(text.len()..text.len(), cx);
        });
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.talks").entered();
        let c = *cx.colors();
        let waiting = match &self.load {
            Load::Ready(talks) => talks.iter().filter(|talk| talk.waits).count(),
            _ => 0,
        };
        let waiting = (waiting > 0).then(|| {
            let text = match waiting {
                1 => "1 attend ta réponse".to_string(),
                count => format!("{count} attendent ta réponse"),
            };
            div().row().gap(px(6.)).text_color(c.text_soft).child(Dot::new(Tone::Signal)).child(text)
        });
        let title = page_section("Discussion", cx).children(waiting);
        let body = match &self.load {
            Load::Started => div().into_any_element(),
            Load::Slow => skeleton(cx),
            Load::Failed(reason) => self.failed(reason, cx),
            Load::Ready(talks) if talks.is_empty() => {
                div().text_color(c.text_faint).child("Personne n’a encore écrit sur cette PR.").into_any_element()
            }
            Load::Ready(talks) => div()
                .col()
                .gap(px(20.))
                .children(talks.iter().enumerate().map(|(index, talk)| self.talk(index, talk, cx)))
                .into_any_element(),
        };
        let ready = matches!(self.load, Load::Ready(_));
        div()
            .id("talks")
            .test_support()
            .col()
            .child(title)
            .child(div().col().gap(px(16.)).child(body).when(ready, |el| el.child(self.writer(None, cx))))
    }
}

impl Talks {
    fn failed(&self, reason: &str, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        div()
            .col()
            .gap(px(8.))
            .items_start()
            .child(div().child("La discussion n’a pas pu être lue."))
            .child(div().type_small().text_color(c.text_faint).child(reason.to_string()))
            .child(
                Button::new("talks-retry", "Réessayer")
                    .small()
                    .before(Icon::Refresh)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.read(cx))),
            )
            .into_any_element()
    }

    fn talk(&self, index: usize, talk: &Talk, cx: &mut Context<Self>) -> AnyElement {
        match (&talk.place, talk.remarks.first()) {
            (Some(place), _) => self.line(index, place, talk, true, cx),
            (None, Some(remark)) => {
                let author = remark.author.clone();
                let reply = Button::new(("talk-reply", index), "Répondre")
                    .small()
                    .quiet()
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.reply_to(&author, window, cx)));
                div()
                    .id(("talk", index))
                    .test_support()
                    .col()
                    .gap(px(4.))
                    .child(
                        said(remark, talk.waits, cx).children(open(("remark-open", index), &remark.url)).child(reply),
                    )
                    .child(body(remark, cx))
                    .into_any_element()
            }
            (None, None) => div().into_any_element(),
        }
    }

    /// A discussion on one line of the diff. A resolved one stays folded until the user opens it. Under its line,
    /// the discussion leaves out its place.
    fn line(
        &self,
        index: usize,
        place: &TalkPlace,
        talk: &Talk,
        with_place: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = *cx.colors();
        let folded = talk.resolved && !self.unfolded.contains(place);
        let target = Target::Pull { pull: self.pull.clone(), path: Some(place.path.clone()), line: Some(place.line) };
        let spot = div()
            .id(("talk-place", index))
            .test_support()
            .role(Role::Link)
            .aria_label(format!("{} ligne {}", place.path, place.line))
            .row()
            .gap(px(8.))
            .min_w_0()
            .mx(px(-6.))
            .px(px(6.))
            .h(px(size::BUTTON_SMALL))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .child(icon(Icon::File).size(px(size::ICON_SMALL)).flex_none().text_color(c.text_faint))
            .child(div().min_w_0().truncate().type_code().child(place.path.clone()))
            .child(div().flex_none().text_color(c.text_faint).child(format!("ligne {}", place.line)))
            .on_click(go::go(target));
        let state = match (talk.resolved, talk.waits) {
            (true, _) => Some(div().text_color(c.text_faint).child("Résolue").into_any_element()),
            (false, true) => Some(waits(cx).into_any_element()),
            (false, false) => None,
        };
        let fold = talk.resolved.then(|| {
            let place = place.clone();
            let label = if folded {
                format!("Afficher {}", words::count(talk.remarks.len(), "message"))
            } else {
                "Masquer".into()
            };
            Button::new(("talk-fold", index), label).small().quiet().on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    if !this.unfolded.remove(&place) {
                        this.unfolded.insert(place.clone());
                    }
                    cx.notify();
                },
            ))
        });
        let head = div()
            .row()
            .gap(px(10.))
            .px(px(12.))
            .py(px(4.))
            .child(div().fill().min_w_0().row().when(with_place, |el| el.child(spot)))
            .children(state)
            .children(fold)
            .children(talk.remarks.first().and_then(|first| open(("talk-open", index), &first.url)));
        let open = Some(place.clone());
        let replying = self.replies.iter().any(|answer| answer.place == open);
        let remarks = div().col().gap(px(14.)).px(px(12.)).pt(px(4.)).pb(px(10.)).children(
            talk.remarks
                .iter()
                .map(|remark| div().col().gap(px(4.)).child(said(remark, false, cx)).child(body(remark, cx))),
        );
        let foot = match replying {
            true => self.writer(open, cx).into_any_element(),
            false => {
                let place = place.clone();
                Button::new(("talk-answer", index), "Répondre")
                    .small()
                    .quiet()
                    .before(Icon::Message)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_reply(place.clone(), window, cx);
                    }))
                    .into_any_element()
            }
        };
        div()
            .id(("talk", index))
            .test_support()
            .col()
            .border_1()
            .border_color(c.line)
            .rounded(px(size::RADIUS_CARD))
            .child(head)
            .when(!folded, |el| {
                el.child(div().border_t_1().border_color(c.line).child(remarks)).child(
                    div()
                        .when_else(replying, |el| el.col().px(px(8.)), |el| el.row().px(px(6.)))
                        .pb(px(8.))
                        .child(foot),
                )
            })
            .into_any_element()
    }

    /// Where the user writes an answer. Ctrl Enter sends it.
    fn writer(&self, place: Option<TalkPlace>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let answer = match &place {
            None => &self.comment,
            Some(_) => self.replies.iter().find(|answer| answer.place == place).unwrap_or(&self.comment),
        };
        let (id, label, name) = match place {
            None => ("comment", "Commenter", "Commentaire sur la PR"),
            Some(_) => ("send-answer", "Envoyer", "Réponse sur cette ligne"),
        };
        let keys = place.clone();
        let send = place.clone();
        let error = answer.error.clone().map(|error| {
            div()
                .id("answer-error")
                .test_support()
                .aria_label(error.clone())
                .type_small()
                .text_color(c.removed)
                .child(error)
        });
        let cancel = place.clone().map(|place| {
            Button::new("drop-answer", "Annuler").small().quiet().on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.replies.retain(|answer| answer.place.as_ref() != Some(&place));
                    cx.notify();
                },
            ))
        });
        div()
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| this.key_down(&keys, event, cx)))
            .col()
            .border_1()
            .border_color(c.line_strong)
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .child(div().px(px(12.)).pt(px(8.)).pb(px(4.)).child(text_area(&answer.input, name)))
            .child(
                div()
                    .row()
                    .gap(px(4.))
                    .px(px(6.))
                    .pb(px(6.))
                    .child(div().fill().min_w_0().pl(px(6.)).children(error))
                    .children(cancel)
                    .child(
                        Button::new(id, label)
                            .small()
                            .disabled(answer.text(cx).is_empty())
                            .busy(answer.sending)
                            .tip(format!("Envoie le texte sur Gitea  {}", keys::fixed("secondary-enter", cx)))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.send(send.clone(), cx))),
                    ),
            )
    }
}

/// Who wrote, what the review decided, and when.
fn said(remark: &Remark, waits: bool, cx: &App) -> Div {
    let c = *cx.colors();
    let verdict = remark.verdict.map(|verdict| {
        let (mark, color, text) = match verdict {
            Verdict::Approve => (Icon::Check, c.added, "a approuvé"),
            Verdict::RequestChanges => (Icon::Close, c.removed, "demande des changements"),
            Verdict::Comment => (Icon::Message, c.text_faint, "a commenté"),
        };
        div().row().gap(px(4.)).flex_none().text_color(color).child(icon(mark).size(px(size::ICON_SMALL))).child(text)
    });
    div()
        .row()
        .gap(px(8.))
        .h(px(size::BUTTON_SMALL))
        .child(Avatar::new(remark.author.clone()))
        .child(div().flex_none().strong().child(remark.author.clone()))
        .children(verdict)
        .child(div().flex_none().text_color(c.text_faint).child(words::ago(cx.now(), remark.at, cx.zone())))
        .child(div().fill())
        .when(waits, |el| el.child(self::waits(cx)))
}

fn open(id: (&'static str, usize), url: &str) -> Option<Button> {
    let url = url.to_string();
    (!url.is_empty()).then(|| {
        Button::icon(id, Icon::External, "Ouvrir dans Gitea")
            .small()
            .quiet()
            .on_click(move |_, _, cx| cx.open_url(&url))
    })
}

fn waits(cx: &App) -> Div {
    div()
        .row()
        .gap(px(6.))
        .flex_none()
        .text_color(cx.colors().text_soft)
        .child(Dot::new(Tone::Signal))
        .child("Attend ta réponse")
}

fn body(remark: &Remark, cx: &App) -> impl IntoElement {
    div()
        .id(("remark", remark.id as usize))
        .test_support()
        .aria_label(format!("{} a écrit : {}", remark.author, remark.body))
        .type_message()
        .child(markdown(("remark-body", remark.id as usize), remark.body.clone(), cx))
}

/// Three discussions in grey while the forge answers.
fn skeleton(cx: &App) -> AnyElement {
    let c = *cx.colors();
    let bar = |width: f32| div().h(px(10.)).w(relative(width)).rounded(px(size::RADIUS_SMALL)).bg(c.hover);
    div()
        .col()
        .gap(px(20.))
        .children([0.62, 0.8, 0.5].map(|width| div().col().gap(px(8.)).child(bar(0.2)).child(bar(width))))
        .into_any_element()
}
