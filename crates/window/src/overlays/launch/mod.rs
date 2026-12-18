//! Starts a review: what Claude must prove, on which code, and how it writes.

mod draw;
mod objectives;
mod options;
mod say;
mod text;

use crate::{
    client::{Ask as _, News},
    go::Close,
    panel::pull::other_repos,
    words,
};
use gpui_kit::component::input::{InputEvent, InputState};
use objectives::{Editing, Part};
use protocol::{
    Command, ObjectiveTemplate, PromptInfo, PullId, Query, Reply, RepoId, ReviewLaunch, ReviewSettings, WorkspaceId,
    replica::Touch,
};
use std::{
    collections::{BTreeSet, HashSet},
    time::Duration,
};
use text::{Done, Once, SentText};
use ui::prelude::*;

/// A shorter wait shows nothing, so the dialog does not blink.
const PATIENCE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq)]
enum Load {
    Started,
    Slow,
    Failed(String),
    Ready,
}

pub struct Launch {
    pull: PullId,
    workspace: WorkspaceId,
    title: Entity<InputState>,
    detail: Entity<InputState>,
    load: Load,
    options: Vec<ObjectiveTemplate>,
    checked: BTreeSet<String>,
    /// One focus for the whole list. The arrows move the cursor in it.
    list: FocusHandle,
    cursor: usize,
    scroll: ScrollHandle,
    /// The objective that the user wants to remove, before the second click.
    removing: Option<String>,
    editing: Option<Editing>,
    shows_hidden: bool,
    left_out: HashSet<RepoId>,
    /// The text for Claude takes the place of the choices while the user reads it.
    text: Option<(Entity<SentText>, Subscription)>,
    once: Option<Once>,
    text_error: Option<SharedString>,
    busy: bool,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<DismissEvent> for Launch {}

impl Launch {
    pub fn new(pull: PullId, workspace: WorkspaceId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let title = cx.new(|cx| InputState::new(window, cx).placeholder("Écrire une phrase vraie ou fausse"));
            let detail =
                cx.new(|cx| InputState::new(window, cx).placeholder("Où chercher, ce qui compte (facultatif)"));
            let typed = |_: &mut Self, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<Self>| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            };
            let subscriptions = [
                cx.subscribe(&title, typed),
                cx.subscribe(&detail, typed),
                cx.subscribe(&cx.client(), |_, _, news, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell | Touch::Pull(_))) {
                        cx.notify();
                    }
                }),
            ];
            let this = Self {
                pull,
                workspace,
                title,
                detail,
                load: Load::Started,
                options: Vec::new(),
                checked: BTreeSet::new(),
                list: cx.focus_handle(),
                cursor: 0,
                scroll: ScrollHandle::new(),
                removing: None,
                editing: None,
                shows_hidden: false,
                left_out: HashSet::new(),
                text: None,
                once: None,
                text_error: None,
                busy: false,
                _subscriptions: subscriptions,
            };
            this.ask_options(cx);
            this.lose_patience(cx);
            this
        })
    }

    fn lose_patience(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.load == Load::Started {
                    this.load = Load::Slow;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn others(&self, cx: &App) -> Vec<(RepoId, String)> {
        other_repos(&self.pull, &self.workspace, cx)
    }

    fn toggle_repo(&mut self, repo: &RepoId, cx: &mut Context<Self>) {
        if !self.left_out.remove(repo) {
            self.left_out.insert(repo.clone());
        }
        cx.notify();
    }

    fn set_style(&self, change: impl FnOnce(&mut ReviewSettings), cx: &mut Context<Self>) {
        let mut settings = cx.replica().settings.clone();
        change(&mut settings.review);
        cx.command(Command::UpdateSettings(settings.into()));
    }

    /// The dialog stays open if the engine refuses, so the user loses no word.
    fn launch(&mut self, cx: &mut Context<Self>) {
        let launch = self.asked(cx);
        if launch.objectives.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        let answer = cx.command_result(Command::LaunchReview(launch));
        cx.spawn(async move |this, cx| {
            let is_launched = answer.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if is_launched {
                    cx.emit(DismissEvent);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// What the dialog asks to start. The preview of the text uses it too.
    fn asked(&self, cx: &App) -> ReviewLaunch {
        let repos = self.others(cx).into_iter().map(|(repo, _)| repo).filter(|repo| !self.left_out.contains(repo));
        ReviewLaunch {
            pull: self.pull.clone(),
            workspace: self.workspace.clone(),
            objectives: self.objectives(cx),
            repos: repos.collect(),
            prompt: self.once.as_ref().map(|once| once.sent.clone()),
        }
    }

    fn open_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_error = None;
        let prompts = cx.ask(Query::Prompts);
        cx.spawn_in(window, async move |this, cx| {
            let answer = prompts.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match answer {
                    Ok(Reply::Prompts(prompts)) => {
                        let review = prompts.into_iter().find(|prompt| prompt.key == prompts::REVIEW.key);
                        review.into_iter().for_each(|review| this.show_text(review, window, cx));
                    }
                    Ok(_) => {}
                    Err(refusal) => {
                        let (_, detail) = words::refusal(&refusal);
                        this.text_error = Some(words::join(["Le texte ne s’ouvre pas".into(), detail]).into());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_text(&mut self, prompt: PromptInfo, window: &mut Window, cx: &mut Context<Self>) {
        let text = SentText::new(prompt, self.asked(cx), self.once.clone(), window, cx);
        let events = cx.subscribe_in(&text, window, |this: &mut Self, _, done: &Done, window, cx| {
            if let Done::Chosen(once) = done {
                this.once.clone_from(once);
            }
            this.text = None;
            this.title.focus_handle(cx).focus(window, cx);
            cx.notify();
        });
        self.removing = None;
        self.editing = None;
        text.focus_handle(cx).focus(window, cx);
        self.text = Some((text, events));
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.text.is_some() {
            return;
        }
        let modifiers = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if let Some(part) = self.editing.as_ref().and_then(|editing| editing.focused(window, cx)) {
            if key == "enter" && (part == Part::Title || modifiers.secondary(cx)) {
                self.save_edit(window, cx);
                cx.stop_propagation();
            }
            return;
        }
        let writes = [&self.title, &self.detail].into_iter().any(|input| input.focus_handle(cx).is_focused(window));
        let lists = self.list.is_focused(window);
        let cursor = self.place(cx);
        match key {
            "enter" if modifiers.secondary(cx) => self.launch(cx),
            _ if modifiers.modified() => return,
            "enter" if writes || (lists && self.removing.is_none()) => self.launch(cx),
            "down" if writes && !self.listed(false, cx).is_empty() => self.list.focus(window, cx),
            _ if !lists => return,
            "up" if cursor == 0 => self.title.focus_handle(cx).focus(window, cx),
            "up" => self.cursor = cursor - 1,
            "down" => self.cursor = cursor + 1,
            "space" => self.toggle(cursor, cx),
            "f2" => self.edit(cursor, window, cx),
            "delete" | "backspace" => self.remove(cursor, cx),
            "enter" => {
                if let Some(key) = self.removing.take() {
                    self.forget(key, window, cx);
                }
            }
            _ => return,
        }
        if lists {
            self.scroll.scroll_to_item(self.place(cx));
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Escape answers the question, then leaves the form, then closes the dialog.
    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.removing.take().is_some() {
            cx.notify();
        } else if self.editing.is_some() {
            self.stop_editing(window, cx);
        } else {
            cx.propagate();
        }
    }
}

impl Focusable for Launch {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.title.focus_handle(cx)
    }
}
