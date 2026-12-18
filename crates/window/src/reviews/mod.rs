//! The page of the reviews, and the left part of a review that has no conversation yet.

pub mod arrived;
mod draw;
mod overview;
mod say;
pub mod talks;

pub use overview::Overview;

use crate::{
    client::{Ask as _, News},
    go::{self, Go, Overlay, Target},
    panel::pull::{treat, workspace_of},
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{
    Command, Live, MessageState, ObjectiveTemplate, Pull, PullId, Query, Refusal, ReviewSettings,
    replica::{PullGroup, Touch},
};
use std::{collections::BTreeMap, time::Duration};
use ui::prelude::*;

const GROUPS: [PullGroup; 4] = [PullGroup::ToRead, PullGroup::NotReviewed, PullGroup::Mine, PullGroup::Sent];
/// A shorter wait shows nothing, so an empty page does not blink.
const PATIENCE: Duration = Duration::from_millis(300);

/// The engine gives all the objectives. The window offers only those that the user did not hide.
pub fn is_hidden(objective: &ObjectiveTemplate, settings: &ReviewSettings) -> bool {
    settings.hidden.contains(&objective.key)
}

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Group { group: PullGroup, count: usize, is_first: bool },
    Pull { pull: PullId, group: PullGroup, is_last: bool },
}

/// A pull request that the user pasted and that is not in the list.
#[derive(Debug, Clone, PartialEq)]
struct Pasted {
    url: String,
    slug: String,
    number: u32,
    step: Step,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Offered,
    Asked,
    Failed(String),
}

pub struct ReviewsPage {
    search: Entity<InputState>,
    repo: Option<String>,
    repos: Vec<(String, usize)>,
    choosing: bool,
    lines: Vec<Line>,
    picked: Option<PullId>,
    pasted: Option<Pasted>,
    /// The pull request of the link, until the replica has it.
    found: Option<PullId>,
    /// The list is complete, or the engine had the time to send it.
    settled: bool,
    list: ListState,
    _wait: Task<()>,
    _subscriptions: [Subscription; 2],
}

impl ReviewsPage {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Chercher ou coller un lien Gitea"));
            let client = cx.client();
            let subscriptions = [
                cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => {
                        this.settled = true;
                        if let Some(pasted) = this.pasted.as_mut().filter(|pasted| pasted.step == Step::Asked) {
                            pasted.step = Step::Offered;
                        }
                        this.ask_messages(cx);
                        this.refresh(cx);
                    }
                    News::Live(live) => {
                        if let Live::LinkRead { url, found } = &**live {
                            this.answered(url, found, window, cx);
                        }
                    }
                    News::Touch(Touch::Shell) => cx.notify(),
                    News::Touch(Touch::Pull(_)) => {
                        this.refresh(cx);
                        this.arrived(window, cx);
                    }
                    _ => {}
                }),
                cx.subscribe(&search, |this: &mut Self, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.found = None;
                        this.picked = None;
                        this.list.scroll_to(ListOffset::default());
                        this.refresh(cx);
                    }
                }),
            ];
            let mut this = Self {
                search,
                repo: None,
                repos: Vec::new(),
                choosing: false,
                lines: Vec::new(),
                picked: None,
                pasted: None,
                found: None,
                settled: false,
                list: ListState::new(0, ListAlignment::Top, px(200.)),
                _wait: cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PATIENCE).await;
                    let _ = this.update(cx, |this: &mut Self, cx| {
                        this.settled = true;
                        cx.notify();
                    });
                }),
                _subscriptions: subscriptions,
            };
            this.ask_messages(cx);
            this.refresh(cx);
            this
        })
    }

    /// The list counts the messages, and the engine gives them only for a review that a screen asked.
    fn ask_messages(&self, cx: &mut Context<Self>) {
        let pulls: Vec<_> = cx.replica().pulls_in(PullGroup::ToRead).into_iter().map(|pull| pull.id.clone()).collect();
        for pull in pulls {
            cx.ask(Query::Review { pull }).detach();
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value();
        let link = say::link(&text);
        let mut repos: BTreeMap<String, usize> = BTreeMap::new();
        let mut lines = Vec::new();
        for group in GROUPS {
            let pulls = cx.replica().pulls_in(group);
            for pull in &pulls {
                *repos.entry(pull.slug.clone()).or_default() += 1;
            }
            let is_shown = |pull: &&&Pull| match &link {
                Some((slug, number)) => pull.number == *number && pull.slug.eq_ignore_ascii_case(slug),
                None => self.repo.as_ref().is_none_or(|repo| *repo == pull.slug) && say::matches(pull, &text),
            };
            let shown: Vec<_> = pulls.iter().filter(is_shown).map(|pull| pull.id.clone()).collect();
            let count = shown.len();
            if count > 0 {
                lines.push(Line::Group { group, count, is_first: lines.is_empty() });
            }
            let line = |(index, pull)| Line::Pull { pull, group, is_last: index + 1 == count };
            lines.extend(shown.into_iter().enumerate().map(line));
        }
        self.repos = repos.into_iter().collect();
        self.repos.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if self.repo.as_ref().is_some_and(|repo| !self.repos.iter().any(|(slug, _)| slug == repo)) {
            self.repo = None;
        }
        let is_new = |(slug, number): &(String, u32)| {
            self.pasted.as_ref().is_none_or(|pasted| (&pasted.slug, &pasted.number) != (slug, number))
        };
        match link.filter(|_| lines.is_empty()) {
            None => self.pasted = None,
            Some(link) if is_new(&link) => {
                let url = text.trim().to_string();
                self.pasted = Some(Pasted { url, slug: link.0, number: link.1, step: Step::Offered });
            }
            Some(_) => {}
        }
        if self.lines != lines {
            let top = self.list.logical_scroll_top();
            self.list.reset(lines.len());
            self.list.scroll_to(top);
            self.lines = lines;
        }
        let is_here = self.picked.as_ref().is_some_and(|picked| self.pulls().any(|pull| pull == picked));
        if !is_here {
            let first = self.pulls().next().cloned();
            self.picked = first.filter(|_| !text.trim().is_empty());
        }
        cx.notify();
    }

    fn pulls(&self) -> impl Iterator<Item = &PullId> {
        self.lines.iter().filter_map(|line| if let Line::Pull { pull, .. } = line { Some(pull) } else { None })
    }

    /// The messages of a review that leave with « Tout envoyer ».
    fn ready(pull: &PullId, cx: &App) -> usize {
        let is_ready = |m: &&protocol::ReviewMessage| {
            !m.aside && matches!(m.state, MessageState::Draft | MessageState::Failed { .. })
        };
        cx.replica().messages_of(pull).into_iter().filter(is_ready).count()
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(pasted) = self.pasted.as_mut().filter(|pasted| pasted.step != Step::Asked) else { return };
        pasted.step = Step::Asked;
        let url = pasted.url.clone();
        let sent = cx.command_result(Command::WatchPull { url: url.clone() });
        cx.spawn(async move |this, cx| {
            if let Err(refusal) = sent.await {
                let _ = this.update(cx, |this, cx| this.link_failed(&url, &refusal, cx));
            }
        })
        .detach();
        cx.notify();
    }

    fn answered(&mut self, url: &str, found: &Result<PullId, Refusal>, window: &mut Window, cx: &mut Context<Self>) {
        match found {
            Err(refusal) => self.link_failed(url, refusal, cx),
            Ok(pull) if say::link(&self.search.read(cx).value()) == say::link(url) => {
                self.found = Some(pull.clone());
                self.arrived(window, cx);
            }
            Ok(_) => {}
        }
    }

    fn link_failed(&mut self, url: &str, refusal: &Refusal, cx: &mut Context<Self>) {
        if let Some(pasted) = self.pasted.as_mut().filter(|pasted| pasted.url == url) {
            pasted.step = Step::Failed(say::bad_link(refusal));
            cx.notify();
        }
    }

    /// Opens the pull request of the link.
    fn arrived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pull) = self.found.take_if(|pull| cx.replica().pulls.contains_key(pull)) else { return };
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        window.dispatch_action(Box::new(Go(Target::Review(pull))), cx);
    }

    fn filter(&mut self, repo: Option<String>, cx: &mut Context<Self>) {
        (self.repo, self.choosing) = (repo, false);
        self.list.scroll_to(ListOffset::default());
        self.refresh(cx);
    }

    /// The arrows move in the list while the search keeps the focus.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if self.choosing || modifiers.modified() || !self.search.focus_handle(cx).is_focused(window) {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "enter" if self.pasted.is_some() => self.follow(cx),
            "enter" => {
                let Some(pull) = self.picked.clone() else { return };
                window.dispatch_action(Box::new(Go(Target::Review(pull))), cx);
            }
            "escape" if !self.search.read(cx).value().is_empty() => {
                self.search.update(cx, |search, cx| search.set_value("", window, cx));
                self.refresh(cx);
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let pulls: Vec<_> = self.pulls().cloned().collect();
        let here = self.picked.as_ref().and_then(|picked| pulls.iter().position(|pull| pull == picked));
        let next = match here {
            Some(here) => here.saturating_add_signed(by).min(pulls.len().saturating_sub(1)),
            None => 0,
        };
        self.picked = pulls.get(next).cloned();
        let is_picked = |line: &Line| matches!(line, Line::Pull { pull, .. } if Some(pull) == self.picked.as_ref());
        if let Some(line) = self.lines.iter().position(is_picked) {
            // The head of the first group comes back with its first row.
            self.list.scroll_to_reveal_item(if line == 1 { 0 } else { line });
        }
        cx.notify();
    }

    /// What the button of a row does.
    fn act(pull: &PullId, group: PullGroup, window: &mut Window, cx: &mut App) {
        match group {
            PullGroup::NotReviewed => {
                window.dispatch_action(Box::new(go::Open(Overlay::Launch(pull.clone()))), cx);
            }
            PullGroup::Mine => {
                let joined = cx.replica().pulls.get(pull).and_then(|pull| pull.review.joined.clone());
                match (joined, workspace_of(pull, cx)) {
                    (Some(thread), _) => window.dispatch_action(Box::new(Go(Target::Thread(thread))), cx),
                    (None, Some(workspace)) => treat(pull.clone(), workspace, window, cx),
                    (None, None) => window.dispatch_action(Box::new(Go(Target::Review(pull.clone()))), cx),
                }
            }
            PullGroup::ToRead | PullGroup::Sent => {
                window.dispatch_action(Box::new(Go(Target::Review(pull.clone()))), cx);
            }
        }
    }
}

impl Focusable for ReviewsPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.focus_handle(cx)
    }
}

impl Render for ReviewsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.reviews").entered();
        self.page(cx)
    }
}
