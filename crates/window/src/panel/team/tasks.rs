//! The tasks in the card of the swarm: the task list of Claude, then the one of each agent that keeps one.

use crate::{
    team::{self, Agent},
    thread::progress::mark,
};
use protocol::{Member, PlanItem, PlanState};
use ui::prelude::*;

pub(super) fn groups(card: SwarmCard, tasks: &[PlanItem], agents: &[Agent]) -> SwarmCard {
    if tasks.is_empty() {
        let empty =
            Empty::new(Icon::Check, "No tasks yet", "When Claude or an agent keeps a task list, it shows here.");
        return card.item(empty);
    }
    let mut members: Vec<Option<&str>> = Vec::new();
    for task in tasks {
        if !members.contains(&task.by.as_deref()) {
            members.push(task.by.as_deref());
        }
    }
    members.sort_by_key(Option::is_some);
    members.into_iter().enumerate().fold(card, |card, (at, member)| {
        let own: Vec<&PlanItem> = tasks.iter().filter(|task| task.by.as_deref() == member).collect();
        let done = own.iter().filter(|task| task.state == PlanState::Done).count();
        let name = match member {
            Some(call) => team::name_of(&Member::Agent(call.into()), agents),
            None => "Claude".into(),
        };
        let items = own.iter().map(|task| (SharedString::from(task.now().to_string()), mark(task.state)));
        let group = TaskGroup::new(("tasks", at), name, format!("{done} of {}", own.len()), items);
        card.item(group.claude(member.is_none()))
    })
}
