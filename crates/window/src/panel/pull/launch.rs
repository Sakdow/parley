//! Starts a review: what must hold after the pull request, where Claude looks first, and what else it reads.

use super::{cost, other_repos, workspace_of};
use crate::{
    client::{Ask as _, News},
    go::Close,
    keys,
};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use protocol::{Command, PullId, RepoId, ReviewLaunch, ReviewSettings, WorkspaceId, replica::Touch};
use std::collections::{HashMap, HashSet};
use ui::prelude::*;

/// The words that the user typed for a pass that did not start. Every button that starts a pass sends them.
#[derive(Default)]
struct Typed(HashMap<PullId, (String, String)>);

impl Global for Typed {}

/// The intent and the focus of the next pass. Without a typed word, they are the ones of the last pass.
pub fn words_of(pull: &PullId, cx: &App) -> (String, String) {
    let typed = cx.try_global::<Typed>().and_then(|typed| typed.0.get(pull).cloned());
    let last = || cx.replica().pulls.get(pull).map(|pull| (pull.review.intent.clone(), pull.review.focus.clone()));
    typed.or_else(last).unwrap_or_default()
}

fn forget(pull: &PullId, cx: &mut App) {
    cx.default_global::<Typed>().0.remove(pull);
}

/// The review runs, or the user gave it up.
pub struct Left {
    pub started: bool,
}

pub struct Launch {
    pull: PullId,
    /// `None` when the app has no workspace to read from.
    workspace: Option<WorkspaceId>,
    intent: Entity<TextareaState>,
    focus: Entity<InputState>,
    left_out: HashSet<RepoId>,
    fresh: bool,
    options: bool,
    busy: bool,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<Left> for Launch {}

impl Launch {
    /// The words and the repositories of the last pass come back, so a second pass starts with one key.
    pub fn new(pull: PullId, workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let review = cx.replica().pulls.get(&pull).map(|pull| pull.review.clone()).unwrap_or_default();
        let (last_intent, last_focus) = words_of(&pull, cx);
        let options = !last_focus.is_empty();
        cx.new(|cx: &mut Context<Self>| {
            let intent = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 8)
                    .placeholder("What must hold after this PR, in your words")
                    .default_value(last_intent)
            });
            let focus = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("Files or one question to look at first")
                    .default_value(last_focus)
            });
            let subscriptions = [
                cx.subscribe(&intent, |this: &mut Self, _, _: &InputEvent, cx| this.keep(cx)),
                cx.subscribe(&focus, |this: &mut Self, _, _: &InputEvent, cx| this.keep(cx)),
                cx.subscribe(&cx.client(), |this: &mut Self, _, news, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell | Touch::Pull(_))) {
                        this.find_workspace(cx);
                        cx.notify();
                    }
                }),
            ];
            let others = workspace.as_ref().map(|workspace| other_repos(&pull, workspace, cx)).unwrap_or_default();
            let left_out = match review.repos.is_empty() {
                true => HashSet::new(),
                false => others.into_iter().map(|(repo, _)| repo).filter(|repo| !review.repos.contains(repo)).collect(),
            };
            let (fresh, busy) = (false, false);
            Self { pull, workspace, intent, focus, left_out, fresh, options, busy, _subscriptions: subscriptions }
        })
    }

    /// The user can add a workspace, or remove this one, while the card is open.
    fn find_workspace(&mut self, cx: &App) {
        let workspaces = &cx.replica().workspaces;
        if !self.workspace.as_ref().is_some_and(|workspace| workspaces.contains_key(workspace)) {
            self.workspace = workspace_of(&self.pull, cx);
        }
    }

    fn words(&self, cx: &App) -> (String, String) {
        (self.intent.read(cx).value().to_string(), self.focus.read(cx).value().to_string())
    }

    fn keep(&self, cx: &mut Context<Self>) {
        match self.is_written(cx) {
            true => {
                let words = self.words(cx);
                cx.default_global::<Typed>().0.insert(self.pull.clone(), words);
            }
            false => forget(&self.pull, cx),
        }
        cx.notify();
    }

    fn leave(&self, started: bool, cx: &mut Context<Self>) {
        forget(&self.pull, cx);
        cx.emit(Left { started });
    }

    /// The user wrote words that no pass has.
    pub fn is_written(&self, cx: &App) -> bool {
        let review = cx.replica().pulls.get(&self.pull).map(|pull| &pull.review);
        let (intent, focus) = review.map_or(("", ""), |review| (&review.intent, &review.focus));
        self.intent.read(cx).value().trim() != intent.trim() || self.focus.read(cx).value().trim() != focus.trim()
    }

    /// The next pass keeps nothing of the last one.
    pub fn set_fresh(&mut self, fresh: bool, cx: &mut Context<Self>) {
        self.fresh = fresh;
        cx.notify();
    }

    pub fn show_options(&mut self, cx: &mut Context<Self>) {
        self.options = true;
        cx.notify();
    }

    fn others(&self, cx: &App) -> Vec<(RepoId, String)> {
        self.workspace.as_ref().map(|workspace| other_repos(&self.pull, workspace, cx)).unwrap_or_default()
    }

    /// The drafts of Claude that a start from scratch drops, if a pass ran before.
    fn last_pass(&self, cx: &App) -> Option<usize> {
        let replica = cx.replica();
        let drafts = replica.messages_of(&self.pull).into_iter();
        let drafts = drafts.filter(|message| message.original.is_some() && message.state.is_editable()).count();
        let has_run = replica.pulls.get(&self.pull).is_some_and(|pull| pull.review.conclusion.is_some());
        (has_run || drafts > 0).then_some(drafts)
    }

    fn toggle_repo(&mut self, repo: &RepoId, cx: &mut Context<Self>) {
        if !self.left_out.remove(repo) {
            self.left_out.insert(repo.clone());
        }
        cx.notify();
    }

    /// The card stays if the engine refuses, so the user loses no word.
    fn launch(&mut self, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone().filter(|_| !self.busy) else { return };
        let repos = self.others(cx).into_iter().map(|(repo, _)| repo).filter(|repo| !self.left_out.contains(repo));
        let (intent, focus) = self.words(cx);
        let launch = ReviewLaunch {
            pull: self.pull.clone(),
            workspace,
            intent: intent.trim().to_string(),
            focus: focus.trim().to_string(),
            repos: repos.collect(),
            fresh: self.fresh,
        };
        self.busy = true;
        let answer = cx.command_result(Command::LaunchReview(launch));
        cx.spawn(async move |this, cx| {
            let started = answer.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                if started {
                    this.leave(started, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Enter in the intent writes a new line. Ctrl Enter starts from anywhere.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        let in_focus = self.focus.focus_handle(cx).is_focused(window);
        let sends = modifiers.secondary(cx) && !modifiers.shift || in_focus && !modifiers.modified();
        if event.keystroke.key == "enter" && sends {
            self.launch(cx);
            cx.stop_propagation();
        }
    }

    /// The title and what the pass does, by where the review is.
    fn says(&self, cx: &App) -> (&'static str, &'static str) {
        let pull = cx.replica().pulls.get(&self.pull);
        let mine = pull.is_some_and(|pull| pull.mine);
        match (self.fresh, self.last_pass(cx).is_some()) {
            (true, _) => ("Start from scratch", "Claude starts a new conversation. The sent comments stay."),
            (false, true) => ("Another review", "Claude starts from the last review and its answers."),
            (false, false) if mine => {
                ("Let Claude read it first", "It proposes comments, and your colleagues see nothing of it.")
            }
            (false, false) => {
                ("Let Claude read it first", "It runs the change and proposes comments. You decide what goes.")
            }
        }
    }

    fn options(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let review = cx.replica().settings.review.clone();
        let others: Vec<Div> = self
            .others(cx)
            .into_iter()
            .enumerate()
            .map(|(index, (repo, name))| {
                let on = !self.left_out.contains(&repo);
                let toggle = cx.listener(move |this, _: &bool, _, cx| this.toggle_repo(&repo, cx));
                let toggle = move |on, window: &mut Window, cx: &mut App| toggle(&on, window, cx);
                switch_line(format!("repo-{index}"), name, on, toggle, cx)
            })
            .collect();
        let reads =
            (!others.is_empty()).then(|| round_named("Claude can also read", plain_lines(Vec::new(), others), cx));
        let french = |review: &mut ReviewSettings, on: bool| review.language = if on { "fr" } else { "en" }.into();
        let styles = [
            style("french", "In French", review.language == "fr", french, cx),
            style("conventional", "Type prefix", review.conventional, |r, on| r.conventional = on, cx),
            style("short", "Short comments", review.short, |r, on| r.short = on, cx),
        ];
        let style = round_named("Comments, for all your reviews", plain_lines(Vec::new(), styles), cx);
        let mut parts = vec![round_pair(reads.into_iter().chain([style])).into_any_element()];
        if let Some(drafts) = self.last_pass(cx) {
            let set = cx.listener(|this, on: &bool, _, cx| this.set_fresh(*on, cx));
            let set = move |on, window: &mut Window, cx: &mut App| set(&on, window, cx);
            let choice = round_choice("fresh", "Start from scratch", cost::scratch(drafts), self.fresh, set, cx);
            parts.push(choice.into_any_element());
        }
        let mut given = vec!["The change, the map of the repo and the checks", "Every comment on the PR"];
        given.push("A copy to run the code, thrown away after");
        if self.last_pass(cx).is_some() && !self.fresh {
            given.push("The last review");
        }
        let given = given.into_iter().map(|text| round_check(text, true, cx));
        parts.push(round_part("Claude starts from", plain_lines(Vec::new(), given), cx).into_any_element());
        parts
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let replica = cx.replica();
        let cost = cost::cost(replica.limits.as_ref(), replica.settings.alerts.limits).unwrap_or_default();
        let has_run = self.last_pass(cx).is_some();
        let start = Button::new("launch", "Start review")
            .primary()
            .key(keys::fixed("secondary-enter", cx))
            .busy(self.busy)
            .disabled(self.workspace.is_none())
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.launch(cx)));
        let name = if self.options { "Fewer options" } else { "Options" };
        let arrow = if self.options { Icon::ChevronUp } else { Icon::ChevronDown };
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.options = !this.options;
            cx.notify();
        });
        let toggle = Button::new("launch-options", name).quiet().after(arrow).on_click(toggle);
        let cancel = has_run.then(|| {
            let leave = cx.listener(|this, _: &ClickEvent, _, cx| this.leave(false, cx));
            Button::new("launch-cancel", "Cancel").quiet().on_click(leave).into_any_element()
        });
        let actions = [start.into_any_element(), toggle.into_any_element()].into_iter().chain(cancel);
        let text = if self.workspace.is_none() { "Add a workspace first".to_string() } else { cost };
        round_foot(actions, text, cx)
    }
}

/// A choice on the comments of all the reviews.
fn style(
    id: &'static str,
    name: &'static str,
    on: bool,
    set: fn(&mut ReviewSettings, bool),
    cx: &mut Context<Launch>,
) -> Div {
    let change = move |on: bool, _: &mut Window, cx: &mut App| {
        let mut settings = cx.settings().clone();
        set(&mut settings.review, on);
        cx.command(Command::UpdateSettings(settings.into()));
    };
    switch_line(id, name, on, change, cx)
}

impl Focusable for Launch {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.intent.focus_handle(cx)
    }
}

impl Render for Launch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.launch").entered();
        let (title, detail) = self.says(cx);
        let focused = self.intent.focus_handle(cx).is_focused(window);
        let intent = write_box(field_area(&self.intent, "Intent"), focused, None::<Div>, cx);
        let focus = self.options.then(|| {
            let focused = self.focus.focus_handle(cx).is_focused(window);
            let field = Field::new(&self.focus, "Look first at").bare().large();
            write_box(field, focused, None::<Div>, cx).id("look-first").test_support().into_any_element()
        });
        let fields = round_fields([intent.into_any_element()].into_iter().chain(focus));
        let options = if self.options { self.options(cx) } else { Vec::new() };
        let has_run = self.last_pass(cx).is_some();
        let card = RoundCard::new("launch-view", title).detail(detail).child(fields).children(options);
        plain_rows([card.child(self.foot(cx))]).capture_key_down(cx.listener(Self::key_down)).on_action(cx.listener(
            move |this, _: &Close, _, cx| {
                if has_run { this.leave(false, cx) } else { cx.propagate() }
            },
        ))
    }
}
