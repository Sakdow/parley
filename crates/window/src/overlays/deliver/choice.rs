//! The plan while the user changes it: which steps stay and what they say.

use super::{Deliver, facts::NoPull, unsent};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use protocol::{DeliveryPlan, PullDraft, RepoDelivery};
use std::rc::Rc;
use ui::prelude::*;

pub struct Choice {
    pub plan: DeliveryPlan,
    pub repos: Vec<RepoChoice>,
    pub follow: bool,
    _typed: Vec<Subscription>,
}

pub struct RepoChoice {
    pub name: String,
    pub files: Rc<[SharedString]>,
    pub commit: bool,
    pub message: Entity<InputState>,
    pub pull: Result<bool, NoPull>,
    /// The commits go to the pull request that is already open.
    pub push: bool,
    pub title: Entity<InputState>,
    pub body: Entity<TextareaState>,
    /// The name of the parent repository.
    pub parent: Option<(String, bool)>,
    pub shows_files: bool,
    /// The last message of the commit. The title of the pull request follows it while the two are the same.
    said: String,
}

impl Choice {
    pub fn new(plan: DeliveryPlan, window: &mut Window, cx: &mut Context<Deliver>) -> Self {
        let repos: Vec<_> = plan.repos.iter().map(|repo| RepoChoice::new(repo, &plan, window, cx)).collect();
        let typed = repos.iter().enumerate().flat_map(|(at, repo)| {
            let message = cx.subscribe_in(&repo.message, window, move |this, _, event, window, cx| {
                this.typed_message(at, event, window, cx);
            });
            let title = cx.subscribe_in(&repo.title, window, |this, _, event: &InputEvent, window, cx| {
                this.typed(event, window, cx);
            });
            [message, title]
        });
        Self { _typed: typed.collect(), follow: plan.follow, plan, repos }
    }

    /// The plan with the steps and the texts that the user keeps.
    pub fn read(&self, cx: &App) -> DeliveryPlan {
        let repos = self.plan.repos.iter().zip(&self.repos).map(|(plan, choice)| {
            let pull = plan.pull.as_ref().filter(|_| choice.sends_pull()).map(|_| PullDraft {
                title: choice.title.read(cx).value().trim().to_string(),
                body: choice.body.read(cx).value().to_string(),
            });
            let message = || choice.message.read(cx).value().trim().to_string();
            RepoDelivery {
                commit: plan.commit.as_ref().filter(|_| choice.commit).map(|_| message()),
                parent: plan.parent.clone().filter(|_| choice.parent.as_ref().is_some_and(|(_, on)| *on)),
                pull,
                push: plan.push && choice.push,
                ..plan.clone()
            }
        });
        DeliveryPlan { repos: repos.collect(), follow: self.follow && self.leaves(), ..self.plan.clone() }
    }

    pub fn sends_pull(&self) -> bool {
        self.repos.iter().any(RepoChoice::sends_pull)
    }

    /// Something goes to the forge, so there are checks to follow.
    pub fn leaves(&self) -> bool {
        self.repos.iter().any(|repo| repo.push || repo.sends_pull())
    }
}

impl RepoChoice {
    fn new(plan: &RepoDelivery, all: &DeliveryPlan, window: &mut Window, cx: &mut Context<Deliver>) -> Self {
        use crate::client::Ask as _;
        let replica = cx.replica();
        let name = replica.repos.get(&plan.repo).map(|repo| repo.name.clone()).unwrap_or_default();
        let pull = if plan.pull.is_some() { Ok(true) } else { Err(NoPull::read(plan, replica)) };
        // A parent that nobody delivers can wait for the merge of the pull request.
        let parent = plan.parent.as_ref().and_then(|id| {
            let name = replica.repos.get(id)?.name.clone();
            Some((name, all.repos.iter().any(|repo| repo.repo == *id)))
        });
        let own = unsent::of(&all.thread, &plan.repo, cx);
        let said = own.message.or_else(|| plan.commit.clone()).unwrap_or_default();
        let draft = plan.pull.clone().unwrap_or(PullDraft { title: String::new(), body: String::new() });
        let line = |text: String, window: &mut Window, cx: &mut Context<Deliver>| {
            cx.new(|cx| InputState::new(window, cx).default_value(text))
        };
        Self {
            name,
            files: plan.files.iter().map(SharedString::from).collect(),
            commit: plan.commit.is_some(),
            message: line(said.clone(), window, cx),
            pull,
            push: plan.push,
            title: line(own.title.unwrap_or(draft.title), window, cx),
            body: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(3, 10)
                    .placeholder("What the PR changes and why")
                    .default_value(own.body.unwrap_or(draft.body))
            }),
            parent,
            shows_files: false,
            said,
        }
    }

    pub fn sends_pull(&self) -> bool {
        self.pull == Ok(true)
    }

    pub fn follow_message(&mut self, window: &mut Window, cx: &mut Context<Deliver>) {
        let said = self.message.read(cx).value().to_string();
        if self.title.read(cx).value() == self.said {
            self.title.update(cx, |title, cx| title.set_value(said.clone(), window, cx));
        }
        self.said = said;
    }
}
