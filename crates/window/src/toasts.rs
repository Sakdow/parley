//! What the window says about the last action, at the bottom right. A line leaves after a few seconds.

use crate::{
    client::{Ask as _, News},
    go::{self, Tell, Then},
    shell::NOTICE,
    words,
};
use protocol::{Live, Refusal, RefusalCode, replica::Touch};
use ui::prelude::*;

/// The toasts stay clear of the buttons at the foot of a page.
const ABOVE_FOOT: f32 = 68.;
/// A tall question leaves this place for one toast, under the head of the page.
const UNDER_HEAD: f32 = 180.;
/// The space between the toasts, the edge of the window and the message box.
const BESIDE: f32 = 16.;
/// The name of the place of a message box and of what is on it. See [`ui::pixel::spot`].
pub const TALK: &str = "talk";
/// The messages about the actions of the user that show at the same time.
const MOST: usize = 4;

pub struct Toasts {
    notices: Vec<(u64, Refusal)>,
    /// What the user just did, with the button that takes it back.
    told: Vec<(u64, Tell)>,
    last: u64,
    /// The page has a message box.
    pub talks: bool,
    _news: Subscription,
}

impl Toasts {
    /// A message box at the right of the window keeps its buttons free, and those of its question.
    fn bottom(&self, window: &Window, cx: &App) -> Pixels {
        let size = window.viewport_size();
        let talk = ui::pixel::spot_of(TALK, window, cx).filter(|talk| self.talks && talk.size.width > px(0.));
        let under = talk.filter(|talk| talk.right() > size.width - px(BESIDE + TOAST));
        let room = (size.height - px(UNDER_HEAD)).max(px(ABOVE_FOOT));
        under.map_or(px(ABOVE_FOOT), |talk| (size.height - talk.top() + px(8.)).clamp(px(ABOVE_FOOT), room))
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            Self {
                notices: Vec::new(),
                told: Vec::new(),
                last: 0,
                talks: false,
                _news: cx.subscribe_in(&client, window, |this: &mut Self, _, news, _, cx| this.hear(news, cx)),
            }
        })
    }

    fn hear(&mut self, news: &News, cx: &mut Context<Self>) {
        match news {
            // The editor shows both texts and asks which one to keep.
            News::Refused(refusal) if refusal.code == RefusalCode::Changed => {}
            News::Refused(refusal) => self.notice(refusal.clone(), cx),
            News::Touch(Touch::Todo) => self.forget_taken_back(cx),
            News::Live(live) => {
                if let Live::Trouble { refusal, .. } = &**live {
                    self.notice(refusal.clone(), cx);
                }
            }
            _ => {}
        }
    }

    fn notice(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        self.notices.retain(|(_, old)| *old != refusal);
        self.last += 1;
        let id = self.last;
        self.notices.push((id, refusal));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTICE).await;
            let _ = this.update(cx, |this, cx| {
                this.notices.retain(|(other, _)| *other != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The same message two times shows one time. Two actions with the same words keep the two ways back.
    pub fn tell(&mut self, tell: Tell, cx: &mut Context<Self>) {
        let comes_back = |old: &Tell| matches!(old.then, Some((_, Then::Send(_) | Then::Run(_))));
        self.told.retain(|(_, old)| old.text != tell.text || comes_back(old) && old.then != tell.then);
        self.told.drain(..self.told.len().saturating_sub(MOST - 1));
        self.last += 1;
        let (id, lasts) = (self.last, tell.lasts);
        self.told.push((id, tell));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(lasts).await;
            let _ = this.update(cx, |this, cx| this.forget(id, cx));
        })
        .detach();
        cx.notify();
    }

    /// The user can take an action back without the button of its message.
    fn forget_taken_back(&mut self, cx: &mut Context<Self>) {
        let replica = cx.replica();
        let is_taken_back = |then: &Then| matches!(then, Then::Send(command) if replica.is_so(command));
        self.told.retain(|(_, tell)| !tell.then.as_ref().is_some_and(|(_, then)| is_taken_back(then)));
        cx.notify();
    }

    fn forget(&mut self, id: u64, cx: &mut Context<Self>) {
        self.told.retain(|(other, _)| *other != id);
        cx.notify();
    }

    fn said(&self, cx: &mut Context<Self>) -> Vec<ToastLine> {
        let line = |(id, tell): &(u64, Tell)| {
            let id = *id;
            let close = cx.listener(move |this, _: &ClickEvent, _, cx| this.forget(id, cx));
            let close = Button::icon(("told-close", id as usize), Icon::Close, "Close").small().on_click(close);
            let line = ToastLine::new(("told", id as usize), tell.text.clone());
            let Some((name, then)) = &tell.then else { return line.child(close) };
            // Only an action that comes back counts its time.
            let line = if matches!(then, Then::Go(_)) { line } else { line.drains(tell.lasts) };
            let then = then.clone();
            let act = cx.listener(move |_, event: &ClickEvent, window, cx| {
                match &then {
                    Then::Send(command) => cx.command((**command).clone()),
                    Then::Go(target) => go::go(target.clone())(event, window, cx),
                    Then::Run(run) => (run.0)(window, cx),
                }
                // The action leaves from the button, so the line goes after it.
                let this = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| this.forget(id, cx));
                });
            });
            line.child(Button::new(("told-act", id as usize), *name).small().on_click(act)).child(close)
        };
        self.told.iter().map(line).collect()
    }
}

impl Render for Toasts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notices: Vec<_> = self
            .notices
            .iter()
            .map(|(id, refusal)| {
                let (title, detail) = words::refusal(refusal);
                Toast::new(("notice", *id as usize), Tone::Bad, title, detail)
            })
            .collect();
        div()
            .absolute()
            .right(px(BESIDE))
            .bottom(self.bottom(window, cx))
            .col()
            .gap(px(6.))
            .children(notices)
            .children(self.said(cx))
    }
}
