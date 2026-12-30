//! What the window says about the last action, at the bottom right. A line leaves after a few seconds.

use crate::{
    client::{Ask as _, News},
    go::{self, Tell, Then},
    shell::NOTICE,
    words,
};
use protocol::{Live, Refusal, RefusalCode};
use ui::prelude::*;

/// The toasts stay clear of the message box and of the buttons at the foot of a page.
const ABOVE_FOOT: f32 = 68.;

pub struct Toasts {
    notices: Vec<(u64, Refusal)>,
    /// What the user just did, with the button that takes it back.
    told: Vec<(u64, Tell)>,
    last: u64,
    _news: Subscription,
}

impl Toasts {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            Self {
                notices: Vec::new(),
                told: Vec::new(),
                last: 0,
                _news: cx.subscribe_in(&client, window, |this: &mut Self, _, news, _, cx| this.hear(news, cx)),
            }
        })
    }

    fn hear(&mut self, news: &News, cx: &mut Context<Self>) {
        match news {
            // The editor shows both texts and asks which one to keep.
            News::Refused(refusal) if refusal.code == RefusalCode::Changed => {}
            News::Refused(refusal) => self.notice(refusal.clone(), cx),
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

    /// The same message two times shows one time, with the last button.
    pub fn tell(&mut self, tell: Tell, cx: &mut Context<Self>) {
        self.told.retain(|(_, old)| old.text != tell.text);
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
            .right(px(16.))
            .bottom(px(ABOVE_FOOT))
            .col()
            .gap(px(6.))
            .children(notices)
            .children(self.said(cx))
    }
}
