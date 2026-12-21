//! The page of a new thread. The thread works on all the repositories of the workspace.

use crate::{
    client::Ask as _,
    go::{self, Target},
    health::Health,
    thread::composer::{Composer, ComposerEvent},
};
use protocol::{Attachment, Command, NewThread, Outgoing, SendWhen, Subject, ThreadId, TurnId, WorkspaceId};
use ui::prelude::*;

pub struct NewThreadPage {
    workspace: Option<WorkspaceId>,
    composer: Entity<Composer>,
    health: Entity<Health>,
    _composer: Subscription,
}

impl NewThreadPage {
    pub fn new(workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let composer = Composer::new(None, window, cx);
            if let Some(workspace) = workspace.clone() {
                composer.update(cx, |composer, _| composer.set_workspace(workspace));
            }
            Self {
                _composer: cx.subscribe_in(&composer, window, |this: &mut Self, _, event, window, cx| {
                    this.hear(event, window, cx)
                }),
                workspace,
                composer,
                health: Health::new(cx),
            }
        })
    }

    pub fn attach(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        self.composer.update(cx, |composer, cx| composer.attach(attachment, cx));
    }

    fn hear(&mut self, event: &ComposerEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ComposerEvent::Send { text, attachments, .. } = event else { return };
        let Some(workspace) = self.workspace.clone() else { return };
        let thread = ThreadId::new();
        let (mode, model, effort) =
            self.composer.read_with(cx, |composer, _| (composer.mode, composer.model.clone(), composer.effort));
        let repos = cx.replica().workspaces.get(&workspace).map(|w| w.repos.clone()).unwrap_or_default();
        let subjects = repos.into_iter().map(|repo| Subject::Repo { repo }).collect();
        cx.command(Command::CreateThread(NewThread { id: thread.clone(), workspace, subjects, mode, model, effort }));
        cx.command(Command::Send(Outgoing {
            thread: thread.clone(),
            turn: TurnId::new(),
            text: text.clone(),
            attachments: attachments.clone(),
            when: SendWhen::Now,
        }));
        window.dispatch_action(Box::new(go::Go(Target::Started(thread))), cx);
    }
}

impl Focusable for NewThreadPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Render for NewThreadPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let drop = cx.listener(|this, paths: &ExternalPaths, window, cx| {
            let paths = paths.paths().to_vec();
            this.composer.update(cx, |composer, cx| composer.attach_paths(paths, cx));
            this.composer.focus_handle(cx).focus(window, cx);
        });
        div()
            .id("new-thread")
            .size_full()
            .drag_over::<ExternalPaths>(move |style, _, _, _| style.bg(c.hover))
            .on_drop(drop)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .px(px(40.))
            .pt(px(28.))
            .pb(px(120.))
            .child(
                div()
                    .w_full()
                    .max_w(px(820.))
                    .col()
                    .child(
                        div()
                            .col()
                            .items_center()
                            .gap(px(18.))
                            .pb(px(24.))
                            .child(Mark::new(56.))
                            .child(div().type_page().child("What are you working on?")),
                    )
                    .child(self.health.clone())
                    .child(self.composer.clone()),
            )
    }
}
