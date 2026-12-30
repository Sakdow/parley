//! Who works, and in which order. A profile is an agent: its face, its prompt, its model and its rights. A step says
//! what must be done and which profile does it. A list puts steps in an order. The user owns the three: the app only
//! gives the first ones, and their texts are in the prompts.

use crate::*;
use serde::{Deserialize, Serialize};

/// The profile that leads: it talks to the user, and gives the work to the others.
pub const LEAD: &str = "claude";
const WRITER: &str = "writer";
/// The list of steps of a new ticket.
pub const FIRST_LIST: &str = "end-to-end";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CrewSettings {
    /// The profiles that the user made, and the ones of the app that the user changed.
    pub profiles: Vec<Profile>,
    /// The same for the steps.
    pub steps: Vec<StepModel>,
    pub lists: Vec<StepList>,
    /// The list that a new ticket starts with, by its id.
    pub first: String,
}

impl Default for CrewSettings {
    fn default() -> Self {
        Self { profiles: Vec::new(), steps: Vec::new(), lists: Vec::new(), first: FIRST_LIST.into() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// In kebab case. It never changes, because the steps name it.
    pub id: String,
    pub name: String,
    pub face: Face,
    /// The place of the hue among the five of the app. `None` is the color of the faces.
    pub hue: Option<u8>,
    /// What it does, in one line. Claude reads it to choose who works.
    pub does: String,
    /// Empty for a profile of the app that keeps its text, the prompt `profile_<id>`.
    pub prompt: String,
    /// `None` takes the model of the settings.
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub rights: Rights,
    /// The workspace that knows it. `None` is each workspace.
    pub workspace: Option<WorkspaceId>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    Lead,
    Planner,
    Writer,
    Tester,
    Reviewer,
    Reader,
    Ghost,
    Star,
    #[default]
    #[serde(other)]
    Box,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rights {
    pub edit: bool,
    /// It works in its own copy of the repository.
    pub own_copy: bool,
    pub run: bool,
    pub web: bool,
    /// The servers that the workspace connects.
    pub tools: bool,
}

impl Default for Rights {
    fn default() -> Self {
        Self { edit: false, own_copy: false, run: false, web: false, tools: true }
    }
}

/// A profile that a repository shares in `.claude/agents`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedProfile {
    pub repo: RepoId,
    pub profile: Profile,
}

/// A step that the user puts in the lists.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepModel {
    pub id: String,
    pub name: String,
    pub sign: Sign,
    /// The profile that does it, by its id.
    pub profile: String,
    /// Empty for a step of the app that keeps its text, the prompt `step_<id>`.
    pub prompt: String,
    pub gives: Gives,
    /// `None` takes the one of the profile.
    pub model: Option<String>,
    pub effort: Option<Effort>,
    /// The work waits for the user after it.
    pub stop: bool,
}

/// What a step gives decides how its result is drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gives {
    Plan,
    /// The files that changed.
    Code,
    /// The tests, one for each point of the ticket.
    Tests,
    /// A list of problems.
    Problems,
    /// The pull requests.
    Pulls,
    /// The next steps: Claude chooses them.
    Steps,
    /// Only its messages.
    Nothing,
    /// A page to read.
    #[default]
    #[serde(other)]
    Page,
}

/// The icon of a step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sign {
    Plan,
    Code,
    Test,
    Eye,
    Pull,
    Search,
    Sheet,
    Plug,
    Flag,
    Lock,
    Gauge,
    Map,
    Mail,
    Box,
    Link,
    #[default]
    #[serde(other)]
    Lamp,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepList {
    pub id: String,
    pub name: String,
    pub steps: Vec<ListedStep>,
}

/// A step in a list, with what the list changes in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListedStep {
    /// The id of the `StepModel`.
    pub step: String,
    pub stop: bool,
    /// The step that runs again if this one finds a problem, by its id. `None` only tells the user.
    pub back: Option<String>,
    /// How many times it runs before it asks the user. 0 is `LOOPS`.
    pub max: u32,
    /// The agents that do it at the same time. 0 lets Claude choose.
    pub workers: u32,
    /// The step as this list changes it. `None` follows the `StepModel`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<Box<StepModel>>,
}

impl Profile {
    fn of_the_app(id: &str, name: &str, face: Face, does: &str, rights: Rights) -> Self {
        Self { id: id.into(), name: name.into(), face, does: does.into(), rights, ..Self::default() }
    }

    /// The profiles that come with the app.
    pub fn all_of_the_app() -> Vec<Self> {
        let all = Rights { edit: true, own_copy: true, run: true, web: true, tools: true };
        let works = Rights { web: false, ..all };
        let reads = Rights::default();
        vec![
            Self::of_the_app(LEAD, "Claude", Face::Lead, "Leads the work and talks to you", all),
            Self::of_the_app("planner", "Planner", Face::Planner, "Says what changes, before any code", reads),
            Self::of_the_app("writer", "Writer", Face::Writer, "Writes the code", works),
            Self::of_the_app("tester", "Tester", Face::Tester, "Proves that it works, or that it does not", works),
            Self::of_the_app(
                "reviewer",
                "Reviewer",
                Face::Reviewer,
                "Reads the change without the conversation",
                Rights { edit: false, ..works },
            ),
            Self::of_the_app(
                "reader",
                "Reader",
                Face::Reader,
                "Finds the facts in the code and the logs",
                Rights { web: true, ..reads },
            ),
        ]
    }

    pub fn is_of_the_app(id: &str) -> bool {
        Self::all_of_the_app().iter().any(|profile| profile.id == id)
    }
}

impl StepModel {
    fn of_the_app(id: &str, name: &str, sign: Sign, profile: &str, gives: Gives) -> Self {
        Self { id: id.into(), name: name.into(), sign, profile: profile.into(), gives, ..Self::default() }
    }

    /// The steps that come with the app.
    pub fn all_of_the_app() -> Vec<Self> {
        vec![
            Self::of_the_app("plan", "Plan", Sign::Plan, "planner", Gives::Plan),
            Self::of_the_app("code", "Code", Sign::Code, "writer", Gives::Code),
            Self::of_the_app("tests", "Tests", Sign::Test, "tester", Gives::Tests),
            Self::of_the_app("review", "Review", Sign::Eye, "reviewer", Gives::Problems),
            Self::of_the_app("pr", "PR", Sign::Pull, "writer", Gives::Pulls),
            Self::of_the_app("research", "Research", Sign::Search, "reader", Gives::Page),
            Self::of_the_app("spec", "Spec", Sign::Sheet, "planner", Gives::Page),
            Self::of_the_app("choose", "Choose steps", Sign::Lamp, LEAD, Gives::Steps),
        ]
    }

    pub fn is_of_the_app(id: &str) -> bool {
        Self::all_of_the_app().iter().any(|step| step.id == id)
    }
}

impl StepList {
    /// `!` after a step stops for the user, and `<` goes back to the code if the step finds a problem.
    fn of_the_app(id: &str, name: &str, steps: &[&str]) -> Self {
        let listed = |code: &&str| ListedStep {
            step: code.trim_end_matches(['!', '<']).into(),
            stop: code.ends_with('!'),
            back: code.ends_with('<').then(|| "code".into()),
            ..ListedStep::default()
        };
        Self { id: id.into(), name: name.into(), steps: steps.iter().map(listed).collect() }
    }

    /// The lists that come with the app.
    pub fn all_of_the_app() -> Vec<Self> {
        vec![
            Self::of_the_app("claude-decides", "Claude decides", &["choose"]),
            Self::of_the_app(FIRST_LIST, "End to end", &["plan!", "code", "tests", "review<", "pr!"]),
            Self::of_the_app("code-only", "Code only", &["plan!", "code", "tests"]),
            Self::of_the_app("spec-only", "Spec only", &["research", "spec!"]),
        ]
    }

    pub fn is_of_the_app(id: &str) -> bool {
        Self::all_of_the_app().iter().any(|list| list.id == id)
    }
}

/// `code-reviewer` from "Code reviewer".
pub fn kebab(name: &str) -> String {
    let clean: String =
        name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    clean.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-")
}

/// The ones of the app in their order, each one as the user left it, then the ones of the user.
fn all<T: Clone>(app: Vec<T>, own: &[T], id: impl Fn(&T) -> &str) -> Vec<T> {
    let changed = |one: &T| own.iter().find(|own| id(own) == id(one)).cloned();
    let kept: Vec<T> = app.iter().map(|one| changed(one).unwrap_or_else(|| one.clone())).collect();
    let made = own.iter().filter(|own| !app.iter().any(|one| id(one) == id(own))).cloned();
    kept.into_iter().chain(made).collect()
}

impl CrewSettings {
    /// The profiles of a workspace: those of the app, then those of the user.
    pub fn profiles(&self, workspace: Option<&WorkspaceId>) -> Vec<Profile> {
        let mut profiles = all(Profile::all_of_the_app(), &self.profiles, |profile| &profile.id);
        profiles.retain(|profile| {
            profile.workspace.is_none() || workspace.is_none() || profile.workspace.as_ref() == workspace
        });
        profiles
    }

    pub fn profile(&self, id: &str) -> Option<Profile> {
        self.profiles(None).into_iter().find(|profile| profile.id == id)
    }

    /// The profile that does a step. The writer takes the steps of a profile that is gone, or that belongs to another
    /// workspace.
    pub fn doer(&self, step: &StepModel, workspace: &WorkspaceId) -> Profile {
        let mut profiles = self.profiles(Some(workspace));
        let at = |id: &str| profiles.iter().position(|profile| profile.id == id);
        at(&step.profile).or_else(|| at(WRITER)).map(|at| profiles.swap_remove(at)).unwrap_or_default()
    }

    pub fn steps(&self) -> Vec<StepModel> {
        all(StepModel::all_of_the_app(), &self.steps, |step| &step.id)
    }

    pub fn step(&self, id: &str) -> Option<StepModel> {
        self.steps().into_iter().find(|step| step.id == id)
    }

    pub fn lists(&self) -> Vec<StepList> {
        all(StepList::all_of_the_app(), &self.lists, |list| &list.id)
    }

    /// The list of a new ticket. The one of the app takes its place when the user deleted it.
    pub fn first_list(&self) -> StepList {
        let lists = self.lists();
        let find = |id: &str| lists.iter().find(|list| list.id == id && !list.steps.is_empty());
        find(&self.first).or_else(|| find(FIRST_LIST)).cloned().unwrap_or_default()
    }

    /// Keeps a profile, in place of the one with the same id. A profile of the app without a change leaves no trace.
    pub fn keep_profile(&mut self, profile: Profile) {
        let is_same = Profile::all_of_the_app().contains(&profile);
        keep(&mut self.profiles, profile, is_same, |one| &one.id);
    }

    pub fn keep_step(&mut self, step: StepModel) {
        let is_same = StepModel::all_of_the_app().contains(&step);
        keep(&mut self.steps, step, is_same, |one| &one.id);
    }

    pub fn keep_list(&mut self, list: StepList) {
        let is_same = StepList::all_of_the_app().contains(&list);
        keep(&mut self.lists, list, is_same, |one| &one.id);
    }

    /// The steps of the profile go to the writer.
    pub fn drop_profile(&mut self, id: &str) {
        self.profiles.retain(|profile| profile.id != id);
        if Profile::is_of_the_app(id) {
            return;
        }
        for step in self.steps().into_iter().filter(|step| step.profile == id) {
            self.keep_step(StepModel { profile: WRITER.into(), ..step });
        }
        let own = self.lists.iter_mut().flat_map(|list| &mut list.steps).filter_map(|step| step.own.as_deref_mut());
        own.filter(|step| step.profile == id).for_each(|step| step.profile = WRITER.into());
    }

    /// The step leaves the lists too.
    pub fn drop_step(&mut self, id: &str) {
        self.steps.retain(|step| step.id != id);
        if StepModel::is_of_the_app(id) {
            return;
        }
        for mut list in self.lists() {
            list.steps.retain(|step| step.step != id);
            list.steps.iter_mut().filter(|step| step.back.as_deref() == Some(id)).for_each(|step| step.back = None);
            self.keep_list(list);
        }
    }

    pub fn drop_list(&mut self, id: &str) {
        self.lists.retain(|list| list.id != id);
        if self.first == id && !StepList::is_of_the_app(id) {
            self.first = FIRST_LIST.into();
        }
    }

    /// Gives an id made from the name to a profile that no work uses yet. Its steps follow it.
    pub fn name_profile(&mut self, id: &str, name: &str) -> String {
        let Some(at) = self.profiles.iter().position(|one| one.id == id) else { return id.into() };
        let old = self.profiles.remove(at);
        let new = self.new_id(name);
        self.profiles.insert(at, Profile { id: new.clone(), name: name.into(), ..old });
        let own = self.lists.iter_mut().flat_map(|list| &mut list.steps).filter_map(|step| step.own.as_deref_mut());
        let steps = self.steps.iter_mut().chain(own);
        steps.filter(|step| step.profile == id).for_each(|step| step.profile.clone_from(&new));
        new
    }

    /// The same for a step. The lists follow it.
    pub fn name_step(&mut self, id: &str, name: &str) -> String {
        let Some(at) = self.steps.iter().position(|one| one.id == id) else { return id.into() };
        let old = self.steps.remove(at);
        let new = self.new_id(name);
        self.steps.insert(at, StepModel { id: new.clone(), name: name.into(), ..old });
        for step in self.lists.iter_mut().flat_map(|list| &mut list.steps) {
            if step.step == id {
                step.step.clone_from(&new);
            }
            if step.back.as_deref() == Some(id) {
                step.back = Some(new.clone());
            }
            step.own.iter_mut().filter(|own| own.id == id).for_each(|own| own.id.clone_from(&new));
        }
        new
    }

    /// The lists that have the step.
    pub fn lists_of(&self, step: &str) -> Vec<StepList> {
        let mut lists = self.lists();
        lists.retain(|list| list.steps.iter().any(|listed| listed.step == step));
        lists
    }

    /// Puts a step in a list, before the steps that read the change or deliver it. It gives the step that comes next.
    pub fn enlist(&mut self, list: &str, step: &StepModel) -> Option<StepModel> {
        let mut list = self.lists().into_iter().find(|one| one.id == list)?;
        let ends = |listed: &ListedStep| {
            self.step(&listed.step).filter(|step| matches!(step.gives, Gives::Problems | Gives::Pulls))
        };
        let next = list.steps.iter().enumerate().find_map(|(at, listed)| Some((at, ends(listed)?)));
        let at = next.as_ref().map_or(list.steps.len(), |(at, _)| *at);
        list.steps.insert(at, ListedStep { step: step.id.clone(), stop: step.stop, ..ListedStep::default() });
        self.keep_list(list);
        next.map(|(_, step)| step)
    }

    /// Takes a step out of a list.
    pub fn delist(&mut self, list: &str, step: &str) {
        let Some(mut list) = self.lists().into_iter().find(|one| one.id == list) else { return };
        list.steps.retain(|listed| listed.step != step);
        list.steps.iter_mut().filter(|listed| listed.back.as_deref() == Some(step)).for_each(|one| one.back = None);
        self.keep_list(list);
    }

    /// An id in kebab case for a new object, that no other one has.
    pub fn new_id(&self, name: &str) -> String {
        let base = kebab(name);
        let base = if base.is_empty() { "own".to_string() } else { base };
        let is_free = |id: &str| {
            !self.profiles(None).iter().any(|one| one.id == id)
                && !self.steps().iter().any(|one| one.id == id)
                && !self.lists().iter().any(|one| one.id == id)
        };
        let mut id = base.clone();
        let mut next = 2;
        while !is_free(&id) {
            id = format!("{base}-{next}");
            next += 1;
        }
        id
    }
}

fn keep<T>(kept: &mut Vec<T>, one: T, is_same: bool, id: impl Fn(&T) -> &str) {
    let at = kept.iter().position(|old| id(old) == id(&one));
    match (at, is_same) {
        (Some(at), true) => drop(kept.remove(at)),
        (Some(at), false) => kept.splice(at..=at, [one]).for_each(drop),
        (None, true) => {}
        (None, false) => kept.push(one),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_step_of_the_app_has_its_profile_and_each_list_has_its_steps() {
        let crew = CrewSettings::default();
        for step in crew.steps() {
            assert!(crew.profile(&step.profile).is_some(), "{} has no profile", step.id);
        }
        for listed in crew.lists().iter().flat_map(|list| &list.steps) {
            assert!(crew.step(&listed.step).is_some(), "{} is not a step", listed.step);
        }
        assert_eq!(crew.first_list().name, "End to end");
    }

    #[test]
    fn a_change_of_the_user_takes_the_place_of_the_one_of_the_app() {
        let mut crew = CrewSettings::default();
        let first = crew.profile("writer").unwrap();
        crew.keep_profile(Profile { name: "Author".into(), ..first.clone() });
        assert_eq!(crew.profiles(None).iter().map(|one| one.name.as_str()).nth(2), Some("Author"));
        crew.keep_profile(first);
        assert!(crew.profiles.is_empty(), "back to the one of the app, nothing stays in the settings");
    }

    #[test]
    fn the_writer_takes_the_steps_of_a_profile_that_goes() {
        let mut crew = CrewSettings::default();
        crew.keep_profile(Profile { id: "careful".into(), name: "Careful".into(), ..Profile::default() });
        let mine = StepModel { profile: "careful".into(), ..crew.step("code").unwrap() };
        crew.keep_step(mine.clone());
        let own = ListedStep { step: "tests".into(), own: Some(Box::new(mine.clone())), ..ListedStep::default() };
        crew.keep_list(StepList { id: "short".into(), name: "Short".into(), steps: vec![own] });
        let workspace = WorkspaceId::from("a");
        assert_eq!(crew.doer(&mine, &workspace).id, "careful");
        crew.drop_profile("careful");
        assert_eq!(crew.step("code").unwrap().profile, WRITER);
        assert_eq!(crew.lists.last().unwrap().steps[0].own.as_ref().unwrap().profile, WRITER);
        assert_eq!(crew.doer(&mine, &workspace).id, WRITER, "a work keeps the step that it started with");
    }

    #[test]
    fn a_step_that_goes_leaves_the_lists() {
        let mut crew = CrewSettings::default();
        crew.keep_step(StepModel {
            id: "docs".into(),
            name: "Docs".into(),
            profile: "writer".into(),
            ..Default::default()
        });
        let mut list = crew.first_list();
        list.steps.push(ListedStep { step: "docs".into(), ..Default::default() });
        crew.keep_list(list);
        crew.drop_step("docs");
        assert!(crew.lists.is_empty() && crew.steps.is_empty());
    }

    #[test]
    fn a_list_keeps_only_the_steps_that_it_changes() {
        let mut crew = CrewSettings::default();
        let list = crew.first_list();
        let mut planned = crew.planned(&list);
        assert_eq!(crew.listed(&planned), list.steps);
        planned[1].model.prompt = "Only the search".into();
        let list = StepList { steps: crew.listed(&planned), ..list };
        assert_eq!(list.steps.iter().filter(|step| step.own.is_some()).count(), 1);
        crew.keep_step(StepModel { name: "Sketch".into(), ..crew.step("plan").unwrap() });
        let planned = crew.planned(&list);
        assert_eq!((planned[0].model.name.as_str(), planned[1].model.prompt.as_str()), ("Sketch", "Only the search"));
    }

    #[test]
    fn a_name_gives_the_id_and_the_steps_and_the_lists_follow() {
        let mut crew = CrewSettings::default();
        crew.keep_profile(Profile { id: "agent".into(), ..Profile::default() });
        crew.keep_step(StepModel { id: "step".into(), profile: "agent".into(), ..StepModel::default() });
        let next = crew.enlist(FIRST_LIST, &crew.step("step").unwrap());
        assert_eq!(next.map(|step| step.name).as_deref(), Some("Review"), "before the step that reads the change");
        assert_eq!(crew.name_profile("agent", "QA writer"), "qa-writer");
        assert_eq!(crew.name_step("step", "QA guide"), "qa-guide");
        assert_eq!(crew.step("qa-guide").unwrap().profile, "qa-writer");
        assert_eq!(crew.lists_of("qa-guide").len(), 1);
        crew.delist(FIRST_LIST, "qa-guide");
        assert!(crew.lists.is_empty(), "the list of the app is as it came");
    }

    #[test]
    fn a_new_id_is_free() {
        let crew = CrewSettings::default();
        assert_eq!(crew.new_id("QA guide"), "qa-guide");
        assert_eq!(crew.new_id("Plan"), "plan-2");
        assert_eq!(crew.new_id("—"), "own");
    }
}
