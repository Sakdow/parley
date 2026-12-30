//! The steps of the tickets and the agents that do them. Their pages are in "Agents".

use super::{
    SettingsPage,
    row::{Group, Line, group},
};
use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use protocol::{Query, Reply, SharedProfile, StepModel, WorkspaceId};
use std::rc::Rc;
use ui::prelude::*;

/// The profiles that the repositories of the workspace share.
#[derive(Default)]
pub struct Shared {
    asking: Option<Task<()>>,
    found: Option<(WorkspaceId, Vec<SharedProfile>)>,
}

impl SettingsPage {
    pub(super) fn steps(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let crew = self.settings(cx).crew;
        let (first, lists, steps) = (crew.first_list(), crew.lists(), crew.steps());
        let profiles = crew.profiles(self.here.as_ref());
        let set = Rc::new(self.set(|s, id: String| s.crew.first = id, cx));
        let pick = Pick::new("first-list", first.name.clone(), |menu| {
            lists.iter().filter(|list| !list.steps.is_empty()).fold(menu, |menu, list| {
                let (set, id) = (set.clone(), list.id.clone());
                menu.item(list.name.clone(), move |_, window, cx| set(id.clone(), window, cx))
                    .checked(list.id == first.id)
            })
        });
        let own = steps.iter().filter(|step| !StepModel::is_of_the_app(&step.id)).count();
        let count = words::count(steps.len(), "step");
        let count = if own == 0 { count } else { format!("{count}, {own} of them yours") };
        let see_steps = Button::new("see-steps", "Open").on_click(go::go(Target::StepList(first.id.clone())));
        let lead = profiles.first().map(|profile| profile.id.clone()).unwrap_or_default();
        let see_profiles = Button::new("see-profiles", "Open").on_click(go::go(Target::Profile(lead)));
        let many = format!("{}, each one with its own prompt", words::count(profiles.len(), "profile"));
        vec![
            group("Tickets", [Line::new("Steps of a new ticket", "You can change them on each ticket").control(pick)]),
            group(
                "Yours",
                [Line::new("Steps", count).control(see_steps), Line::new("Agent profiles", many).control(see_profiles)],
            ),
            group("Shared", self.shared_lines(cx)),
        ]
    }

    /// The answer stays out of the page of another workspace.
    fn found_profiles(&self) -> Option<&[SharedProfile]> {
        let (of, found) = self.shared.found.as_ref()?;
        (Some(of) == self.here.as_ref()).then_some(found.as_slice())
    }

    fn shared_lines(&self, cx: &mut Context<Self>) -> Vec<Line> {
        let look = cx.listener(|this, _: &ClickEvent, _, cx| this.look_for_profiles(cx));
        let button = Button::new("look-profiles", "Look for them")
            .busy(self.shared.asking.is_some())
            .disabled(self.here.is_none())
            .on_click(look);
        let found = self.found_profiles();
        let detail = match found {
            Some([]) => "No profile in the repos of this workspace",
            _ => "The files in .claude/agents of each repo",
        };
        let head = Line::new("Profiles of the repos", detail).control(button);
        let crew = self.settings(cx).crew;
        let line = |(at, SharedProfile { repo, profile }): (usize, &SharedProfile)| {
            let repo = cx.replica().repos.get(repo).map(|repo| repo.name.clone()).unwrap_or_default();
            let detail = words::join([repo, profile.does.clone()].into_iter().filter(|part| !part.is_empty()));
            let button = if crew.profile(&profile.id).is_some() {
                Button::new(("open-shared", at), "Open").on_click(go::go(Target::Profile(profile.id.clone())))
            } else {
                let profile = profile.clone();
                Button::new(("add-shared", at), "Add").on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    let profile = profile.clone();
                    this.change(|settings| settings.crew.keep_profile(profile), cx);
                }))
            };
            Line::new(profile.name.clone(), detail).control(button)
        };
        let rows: Vec<Line> = found.unwrap_or_default().iter().enumerate().map(line).collect();
        std::iter::once(head).chain(rows).collect()
    }

    fn look_for_profiles(&mut self, cx: &mut Context<Self>) {
        let Some(workspace) = self.here.clone() else { return };
        let answer = cx.ask(Query::SharedProfiles { workspace: workspace.clone() });
        self.shared.asking = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                this.shared.asking = None;
                if let Ok(Reply::Profiles(found)) = answer {
                    this.shared.found = Some((workspace, found));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}
