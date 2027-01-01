//! The list of the page: its tabs, and the lines of each one.

use super::{AgentsPage, Now, Shown, Tab, team_room::agent_line};
use crate::{client::Ask as _, crew, go};
use protocol::{Command, Profile, StepList, StepModel, WorkId, WorkspaceId};
use ui::prelude::*;

/// The ones of the user, then the ones of the app.
pub fn parted<T>(all: Vec<T>, id: impl Fn(&T) -> &str, is_of_the_app: impl Fn(&str) -> bool) -> (Vec<T>, Vec<T>) {
    all.into_iter().partition(|one| !is_of_the_app(id(one)))
}

/// The icons of the steps of a list, in their order.
pub fn track_of(list: &StepList, cx: &App) -> Vec<Icon> {
    let steps = cx.replica().settings.crew.planned(list);
    steps.iter().map(|step| crew::sign(step.model.sign)).collect()
}

fn blank_profile(workspace: Option<&WorkspaceId>) -> Profile {
    Profile { hue: Some(0), workspace: workspace.cloned(), ..Profile::default() }
}

pub fn blank_step(profile: &str) -> StepModel {
    StepModel { profile: profile.into(), ..StepModel::default() }
}

/// A list with a name that no other one has.
pub fn copy_of(list: Option<&StepList>, cx: &App) -> StepList {
    let crew = &cx.replica().settings.crew;
    let base = list.map_or_else(|| "My steps".into(), |list| format!("{} 2", list.name));
    let names: Vec<String> = crew.lists().into_iter().map(|list| list.name).collect();
    let mut name = base.clone();
    let mut number = 2;
    while names.contains(&name) {
        name = format!("{base} {number}");
        number += 1;
    }
    let first = || crew.lists().into_iter().find(|list| list.id == "code-only").map(|list| list.steps);
    let steps = list.map(|list| list.steps.clone()).or_else(first).unwrap_or_default();
    StepList { name, steps, ..StepList::default() }
}

impl AgentsPage {
    pub(super) fn head(&self, cx: &mut Context<Self>) -> Div {
        let crew = &cx.replica().settings.crew;
        let at_work = self.workspace.as_ref().map(|workspace| cx.replica().counts(workspace).agents);
        let counts = [
            (Tab::Work, "tab-work", "At work", Some(at_work.unwrap_or_default())),
            (Tab::Activity, "tab-activity", "Activity", None),
            (Tab::Profiles, "tab-profiles", "Profiles", Some(crew.profiles(self.workspace.as_ref()).len())),
            (Tab::Steps, "tab-steps", "Steps", Some(crew.steps().len())),
        ];
        let tabs: Vec<PageTab> = counts
            .into_iter()
            .map(|(tab, id, name, count)| {
                let turn = cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.turn_to(tab, cx);
                });
                let on = tab == self.tab;
                let tab = count.map_or_else(|| PageTab::plain(id, name, on), |count| PageTab::new(id, name, count, on));
                tab.on_click(turn)
            })
            .collect();
        split_head("Agents", self.pause_all(cx), tabs, cx)
    }

    pub(super) fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        let head = self.head(cx);
        let (id, lines) = match self.tab {
            Tab::Work | Tab::Activity => ("agents-at-work", self.work_lines(cx)),
            Tab::Profiles => ("agents-profiles", self.profile_lines(cx)),
            Tab::Steps => ("agents-steps", self.step_lines(cx)),
        };
        split_side(head, split_list(id, lines)).into_any_element()
    }

    /// The works pause between two steps. A conversation can only stop, so this button leaves it.
    fn pause_all(&self, cx: &App) -> Option<PauseButton> {
        let replica = cx.replica();
        let works = self.workspace.iter().flat_map(|workspace| {
            replica.works.values().filter(move |work| &work.workspace == workspace && !work.is_done())
        });
        let (paused, running): (Vec<_>, Vec<_>) = works.partition(|work| work.paused);
        let on = !running.is_empty();
        let ids: Vec<WorkId> = if on { &running } else { &paused }.iter().map(|work| work.id.clone()).collect();
        (self.tab == Tab::Work && !ids.is_empty()).then(|| {
            let tip = if on { "Each work stops after its step" } else { "Each work goes on with its next step" };
            PauseButton::new("pause-all", !on).all().tip(tip).on_click(move |_, _, cx| {
                ids.iter().for_each(|work| cx.command(Command::PauseWork { work: work.clone(), on }));
            })
        })
    }

    fn pick(&self, shown: Shown, cx: &Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let page = cx.weak_entity();
        move |_, window, cx| {
            page.update(cx, |this, cx| this.show(shown.clone(), window, cx)).ok();
        }
    }

    fn work_lines(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let shown = self.shown(cx);
        let line = |row: &super::Row| {
            let of = Shown::Agent(row.who.clone());
            let selected = shown.as_ref() == Some(&of);
            agent_line(row, selected, cx).on_click(self.pick(of, cx))
        };
        let mut lines = Vec::new();
        let mut tight = true;
        for room in &self.rooms {
            let (id, folded, now) = (room.thread.clone(), self.folded.contains(&room.thread), Now::of(room));
            let fold = cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.folded.remove(&id) {
                    this.folded.insert(id.clone());
                }
                cx.notify();
            });
            let title = RoomTitle::new(room.thread.to_string(), room.place.mark.clone(), room.place.title.clone())
                .count(room.rows().count())
                .folded(folded)
                .works(now == Now::Works)
                .asks(now == Now::Asks)
                .tight(std::mem::replace(&mut tight, folded))
                .on_click(go::go(room.place.target.clone()))
                .on_fold(fold);
            lines.push(title.into_any_element());
            if folded {
                continue;
            }
            lines.push(line(&room.lead).into_any_element());
            lines.extend(room.helpers.iter().map(|row| line(row).helper(true).into_any_element()));
        }
        // Without any agent, the page beside the list says it.
        if self.rooms.is_empty() && !self.ended.is_empty() {
            lines.push(split_none("No agent works now.", cx).into_any_element());
        }
        if !self.ended.is_empty() {
            lines.push(split_title("Finished today", false, cx).into_any_element());
            let ended = self.ended.iter().map(|(row, title)| line(row).line(title.clone()).works(false));
            lines.extend(ended.map(IntoElement::into_any_element));
        }
        lines
    }

    fn profile_lines(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let shown = self.shown(cx);
        let profiles = cx.replica().settings.crew.profiles(self.workspace.as_ref());
        let (own, app) = parted(profiles, |one| &one.id, Profile::is_of_the_app);
        let line = |profile: Profile| {
            let of = Shown::Profile(profile.id.clone());
            let or =
                |text: &str, empty: &str| if text.trim().is_empty() { empty.to_string() } else { text.to_string() };
            let id = SharedString::from(format!("profile-{}", profile.id));
            AgentLine::new(id, crew::face(&profile), or(&profile.name, "New profile"))
                .line(or(&profile.does, "No description"))
                .selected(shown.as_ref() == Some(&of))
                .on_click(self.pick(of, cx))
                .into_any_element()
        };
        let add = cx.listener(|this, _: &ClickEvent, window, cx| {
            let blank = blank_profile(this.workspace.as_ref());
            this.make_profile(blank, window, cx);
        });
        let mut lines = vec![PickLine::add("new-profile", "New profile").on_click(add).into_any_element()];
        if !own.is_empty() {
            lines.push(split_title("Yours", false, cx).into_any_element());
            lines.extend(own.into_iter().map(line));
        }
        lines.push(split_title("With the app", false, cx).into_any_element());
        lines.extend(app.into_iter().map(line));
        lines
    }

    fn step_lines(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let shown = self.shown(cx);
        let crew = &cx.replica().settings.crew;
        let first = crew.first_list().id;
        let (own, app) = parted(crew.steps(), |one| &one.id, StepModel::is_of_the_app);
        let mut lines = vec![split_title("Lists for a ticket", true, cx).into_any_element()];
        lines.extend(crew.lists().into_iter().map(|list| {
            let of = Shown::List(list.id.clone());
            PickLine::new(SharedString::from(format!("list-{}", list.id)), list.name.clone())
                .tag((list.id == first).then_some("New tickets"))
                .track(track_of(&list, cx))
                .selected(shown.as_ref() == Some(&of))
                .on_click(self.pick(of, cx))
                .into_any_element()
        }));
        let add = cx.listener(|this, _: &ClickEvent, window, cx| this.make_list(copy_of(None, cx), window, cx));
        lines.push(PickLine::add("new-list", "New list").on_click(add).into_any_element());
        let line = |step: StepModel| {
            let of = Shown::Step(step.id.clone());
            let name = if step.name.trim().is_empty() { "New step".to_string() } else { step.name.clone() };
            PickLine::new(SharedString::from(format!("step-{}", step.id)), name)
                .icon(crew::sign(step.sign))
                .side(crew::name_of(&step.profile, cx))
                .selected(shown.as_ref() == Some(&of))
                .on_click(self.pick(of, cx))
                .into_any_element()
        };
        lines.push(split_title("Your steps", false, cx).into_any_element());
        lines.extend(own.into_iter().map(line));
        let add = cx.listener(|this, _: &ClickEvent, window, cx| this.make_step(blank_step("writer"), window, cx));
        lines.push(PickLine::add("new-step", "New step").on_click(add).into_any_element());
        lines.push(split_title("Steps with the app", false, cx).into_any_element());
        lines.extend(app.into_iter().map(line));
        lines
    }
}
