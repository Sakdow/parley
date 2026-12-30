//! The texts that the user wrote in a plan and did not send. They come back when the plan of the thread opens again.

use super::choice::{Choice, RepoChoice};
use protocol::{PullDraft, RepoDelivery, RepoId, ThreadId};
use std::collections::HashMap;
use ui::prelude::*;

#[derive(Default)]
struct Unsent(HashMap<ThreadId, HashMap<RepoId, Texts>>);

impl Global for Unsent {}

/// Only the texts that differ from the ones that the engine proposed.
#[derive(Clone, Default, PartialEq)]
pub struct Texts {
    pub message: Option<String>,
    pub title: Option<String>,
    pub body: Option<String>,
}

impl Texts {
    fn read(plan: &RepoDelivery, choice: &RepoChoice, cx: &App) -> Self {
        let own = |text: SharedString, proposed: Option<&String>| {
            let proposed = proposed.map(String::as_str).unwrap_or_default();
            (text.as_ref() != proposed).then(|| text.to_string())
        };
        let draft = plan.pull.as_ref();
        Self {
            message: own(choice.message.read(cx).value(), plan.commit.as_ref()),
            title: own(choice.title.read(cx).value(), draft.map(|PullDraft { title, .. }| title)),
            body: own(choice.body.read(cx).value(), draft.map(|PullDraft { body, .. }| body)),
        }
    }
}

pub fn keep(thread: &ThreadId, choice: &Choice, cx: &mut App) {
    let repos = choice.plan.repos.iter().zip(&choice.repos);
    let texts = repos.map(|(plan, choice)| (plan.repo.clone(), Texts::read(plan, choice, cx)));
    let texts: HashMap<_, _> = texts.filter(|(_, texts)| *texts != Texts::default()).collect();
    match texts.is_empty() {
        true => forget(thread, cx),
        false => drop(cx.default_global::<Unsent>().0.insert(thread.clone(), texts)),
    }
}

pub fn of(thread: &ThreadId, repo: &RepoId, cx: &App) -> Texts {
    let kept = cx.try_global::<Unsent>().and_then(|unsent| unsent.0.get(thread)?.get(repo));
    kept.cloned().unwrap_or_default()
}

pub fn forget(thread: &ThreadId, cx: &mut App) {
    cx.default_global::<Unsent>().0.remove(thread);
}
