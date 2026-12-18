//! The left part of a review before it starts: the pull request, what people wrote on it, and the button that
//! starts the review.

use super::talks::Talks;
use crate::{
    client::{Ask as _, News},
    go::{self, LaunchReview, Overlay, Target, TogglePanel},
    keys,
    panel::pull::info,
};
use gpui_kit::TestSupportExt as _;
use protocol::{Command, PullId, replica::Touch};
use ui::prelude::*;

pub struct Overview {
    pull: PullId,
    focus: FocusHandle,
    talks: Entity<Talks>,
    _subscriptions: Vec<Subscription>,
}

impl Overview {
    pub fn new(pull: PullId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let talks = Talks::new(pull.clone(), window, cx);
        // The forge does not move the date of a pull request for a check, so the poll can skip it.
        if let Some(url) = cx.replica().pulls.get(&pull).map(|pull| pull.url.clone()) {
            cx.command(Command::WatchPull { url });
        }
        cx.new(|cx| {
            let client = cx.client();
            let subscriptions = vec![cx.subscribe(&client, |this: &mut Self, _, news, cx| match news {
                News::Loaded => cx.notify(),
                News::Touch(Touch::Pull(pull)) if *pull == this.pull => cx.notify(),
                _ => {}
            })];
            Self { pull, focus: cx.focus_handle(), talks, _subscriptions: subscriptions }
        })
    }
}

impl Focusable for Overview {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Overview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.overview").entered();
        let page = div().id("overview").test_support().track_focus(&self.focus).size_full().overflow_y_scroll();
        let Some(pull) = cx.replica().pulls.get(&self.pull).cloned() else { return page };
        let launch = Button::new("start-review", "Lancer une review")
            .primary()
            .key(keys::of::<LaunchReview>(cx))
            .tip("Tu choisis un objectif. Claude relit la PR pour y répondre, puis te propose des messages.")
            .on_click(go::open(Overlay::Launch(self.pull.clone())));
        let diff = Button::new("see-diff", "Voir le diff")
            .before(Icon::Changes)
            .key(keys::of::<TogglePanel>(cx))
            .on_click(go::go(Target::Pull { pull: self.pull.clone(), path: None, line: None }));
        let title = div()
            .col()
            .child(div().id("pull-title").test_support().type_page().child(pull.title.clone()))
            .child(info::story(&pull, cx).mt(px(4.)))
            .child(info::marks(&pull, cx));
        let body = info::body(&pull, Some(self.talks.clone()), cx);
        page.child(
            page_column()
                .pt(px(30.))
                .pb(px(48.))
                .child(page_title(title, [diff, launch]))
                .child(div().mt(px(28.)).child(body)),
        )
    }
}
