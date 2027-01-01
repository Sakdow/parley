//! The steps of the tickets and the agents that do them. Their pages are in "Agents".

use super::{
    SettingsPage,
    row::{Group, Line, group, line_id},
};
use crate::{
    agents,
    client::Ask as _,
    go::{self, Target},
    words,
};
use protocol::{Command, Query, Reply, SharedProfile, StepList, StepModel, WorkspaceId};
use ui::prelude::*;

/// The icons that a line has the place for.
const MARKS: usize = 8;

/// The profiles that the repositories of the workspace share, and the list that the user makes.
#[derive(Default)]
pub struct Shared {
    asking: Option<Task<()>>,
    /// The engine keeps the new list of steps.
    making: Option<Task<()>>,
    found: Option<(WorkspaceId, Vec<SharedProfile>)>,
}

impl SettingsPage {
    pub(super) fn steps(&self, cx: &mut Context<Self>) -> Vec<Group> {
        let crew = self.settings(cx).crew;
        let (first, steps) = (crew.first_list(), crew.steps());
        let profiles = crew.profiles(self.here.as_ref());
        let own = steps.iter().filter(|step| !StepModel::is_of_the_app(&step.id)).count();
        let count = words::count(steps.len(), "step");
        let count = if own == 0 { count } else { format!("{count}, {own} of them yours") };
        let see_steps = Button::new("see-steps", "Open").on_click(go::go(Target::StepList(first.id.clone())));
        let lead = profiles.first().map(|profile| profile.id.clone()).unwrap_or_default();
        let see_profiles = Button::new("see-profiles", "Open").on_click(go::go(Target::Profile(lead)));
        let many = format!("{}, each one with its own prompt", words::count(profiles.len(), "profile"));
        vec![
            group("Steps of a new ticket", self.lists(cx)),
            group(
                "Yours",
                [Line::new("Steps", count).control(see_steps), Line::new("Agent profiles", many).control(see_profiles)],
            ),
            group("Shared", self.shared_lines(cx)),
        ]
    }

    /// The lists that a new ticket can have. A list without a step cannot start one.
    fn lists(&self, cx: &mut Context<Self>) -> Vec<Line> {
        let crew = self.settings(cx).crew;
        let first = crew.first_list().id;
        let set = self.set(|s, id: String| s.crew.first = id, cx);
        let lists = crew.lists().into_iter().filter(|list| !list.steps.is_empty()).enumerate();
        let line = |(at, list): (usize, StepList)| {
            let is_first = list.id == first;
            let (set, id) = (set.clone(), list.id.clone());
            let pick = move |window: &mut Window, cx: &mut App| {
                if !is_first {
                    set(id.clone(), window, cx);
                }
            };
            let click = pick.clone();
            let radio = Radio::new(("first-list", at), list.name.clone(), is_first)
                .on_pick(move |(), window, cx| pick(window, cx));
            let marks = step_marks(agents::track_of(&list, cx).into_iter().take(MARKS), cx);
            let edit = Button::new(("edit-list", at), "Edit").quiet();
            let edit = edit.on_click(go::go(Target::StepList(list.id.clone())));
            Line::new(list.name.clone(), agents::sum_of(&crew.planned(&list)))
                .lead(radio)
                .control(setting_buttons([marks.into_any_element(), edit.into_any_element()]))
                .click(line_id(("first-list", at)), move |_, window, cx| click(window, cx))
        };
        let mut lines: Vec<Line> = lists.map(line).collect();
        let make = cx.listener(|this, _: &ClickEvent, window, cx| this.make_list(window, cx));
        let make = Button::new("new-list", "Create").busy(self.shared.making.is_some()).on_click(make);
        lines.push(Line::new("Another list", "From the steps that you have").control(make));
        lines
    }

    /// Its page opens once the engine has the list.
    fn make_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut settings = self.settings(cx);
        let list = agents::copy_of(None, cx);
        let id = settings.crew.new_id(&list.name);
        settings.crew.keep_list(StepList { id: id.clone(), ..list });
        let saved = cx.command_result(Command::UpdateSettings(settings.into()));
        self.shared.making = Some(cx.spawn_in(window, async move |this, cx| {
            let is_saved = saved.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.shared.making = None;
                if is_saved {
                    window.dispatch_action(Box::new(go::Go(Target::StepList(id))), cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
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
