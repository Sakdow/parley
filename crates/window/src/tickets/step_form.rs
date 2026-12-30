//! What a step must do and who does it. The page of a ticket, the page of a work and the page Agents use the same form.

use crate::{
    client::Ask as _,
    crew,
    go::{Target, go},
    models, words,
};
use gpui_kit::component::input::{InputEvent, TextareaState};
use protocol::{Effort, Gives, LOOPS, PlannedStep, Profile, Query, Reply, Sign, StepModel, WorkspaceId};
use std::{collections::HashMap, rc::Rc};
use ui::prelude::*;

const ROWS: (usize, usize) = (1, 16);

/// The user changed something in the form.
pub struct StepChanged;

/// The texts of the steps of the app, by the id of the step.
pub type Tasks = Rc<HashMap<String, String>>;

/// Asks the engine for the texts of the steps of the app.
pub fn read_tasks(cx: &mut App) -> Task<Tasks> {
    let asked = cx.ask(Query::Prompts);
    cx.spawn(async move |_| {
        let Ok(Reply::Prompts(prompts)) = asked.await else { return Tasks::default() };
        let texts = prompts.into_iter().filter_map(|prompt| {
            let id = prompt.key.strip_prefix("step_")?.to_string();
            Some((id, prompt.general.unwrap_or(prompt.original).trim().to_string()))
        });
        Rc::new(texts.collect())
    })
}

/// What a step must do: its own text, or the one of the app.
pub fn task_of(model: &StepModel, tasks: &Tasks) -> String {
    match model.prompt.trim() {
        "" => tasks.get(&model.id).cloned().unwrap_or_default(),
        own => own.to_string(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Agent,
    Gives,
    Model,
    Effort,
    Workers,
    Back,
    Max,
}

const GIVES: [(Gives, &str); 3] =
    [(Gives::Page, "A page to read"), (Gives::Problems, "A list of problems"), (Gives::Nothing, "Only its messages")];
const WORKERS: [(u32, &str); 4] = [(0, "Claude chooses"), (1, "One agent"), (2, "Two agents"), (3, "Three agents")];
const TIMES: [(u32, &str); 4] = [(1, "1"), (2, "2"), (3, "3"), (5, "5")];
const SIGNS: [(Sign, &str); 16] = [
    (Sign::Lamp, "Icon lamp"),
    (Sign::Plug, "Icon plug"),
    (Sign::Flag, "Icon flag"),
    (Sign::Search, "Icon search"),
    (Sign::Test, "Icon test"),
    (Sign::Eye, "Icon eye"),
    (Sign::Sheet, "Icon sheet"),
    (Sign::Code, "Icon code"),
    (Sign::Plan, "Icon list"),
    (Sign::Pull, "Icon pull request"),
    (Sign::Lock, "Icon lock"),
    (Sign::Gauge, "Icon gauge"),
    (Sign::Map, "Icon map"),
    (Sign::Mail, "Icon mail"),
    (Sign::Box, "Icon box"),
    (Sign::Link, "Icon link"),
];

pub struct StepForm {
    planned: PlannedStep,
    /// Where the step runs. The steps of the settings run in all the workspaces.
    workspace: Option<WorkspaceId>,
    /// It shows the step of all the lists, so what only one list changes has no place here.
    alone: bool,
    /// The id and the name of the steps before it. It can go back to one of them.
    before: Vec<(String, String)>,
    prompt: Entity<TextareaState>,
    /// The text of the app, which shows while the step has none of its own.
    task: String,
    menu: Option<Pick>,
    _read: Task<()>,
    _typed: Subscription,
}

impl EventEmitter<StepChanged> for StepForm {}

impl StepForm {
    pub fn new(
        planned: PlannedStep,
        before: Vec<(String, String)>,
        workspace: Option<WorkspaceId>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let by = crew::doer(&planned.model, workspace.as_ref(), cx).name;
            let prompt = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(ROWS.0, ROWS.1)
                    .placeholder(format!("What must {by} do here, and what must it give?"))
                    .default_value(planned.model.prompt.clone())
            });
            let typed = cx.subscribe(&prompt, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.type_prompt(cx);
                }
            });
            let is_known = StepModel::is_of_the_app(&planned.model.id);
            let read = match is_known {
                true => {
                    let tasks = read_tasks(cx);
                    cx.spawn_in(window, async move |this, cx| {
                        let tasks = tasks.await;
                        let _ = this.update_in(cx, |this: &mut Self, window, cx| this.learn(&tasks, window, cx));
                    })
                }
                false => Task::ready(()),
            };
            Self {
                planned,
                workspace,
                alone: false,
                before,
                prompt,
                task: String::new(),
                menu: None,
                _read: read,
                _typed: typed,
            }
        })
    }

    /// The form of a step on its own page.
    pub fn for_model(model: StepModel, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let planned = PlannedStep { model, back: None, max: 0, workers: 0, notes: Vec::new() };
        let form = Self::new(planned, Vec::new(), None, window, cx);
        form.update(cx, |form, _| form.alone = true);
        form
    }

    fn doer(&self, cx: &App) -> Profile {
        crew::doer(&self.planned.model, self.workspace.as_ref(), cx)
    }

    pub fn planned(&self, _: &App) -> PlannedStep {
        self.planned.clone()
    }

    fn learn(&mut self, tasks: &Tasks, window: &mut Window, cx: &mut Context<Self>) {
        self.task = tasks.get(&self.planned.model.id).cloned().unwrap_or_default();
        if self.prompt.read(cx).value().trim().is_empty() {
            let task = self.task.clone();
            self.prompt.update(cx, |prompt, cx| prompt.set_value(task, window, cx));
        }
        cx.notify();
    }

    /// A step that keeps the text of the app follows it, so it has no text of its own.
    fn type_prompt(&mut self, cx: &mut Context<Self>) {
        let text = self.prompt.read(cx).value().trim().to_string();
        let own = if text == self.task { String::new() } else { text };
        self.edit(|planned| planned.model.prompt = own, cx);
    }

    fn edit(&mut self, change: impl FnOnce(&mut PlannedStep), cx: &mut Context<Self>) {
        let old = self.planned.clone();
        change(&mut self.planned);
        self.menu = None;
        if self.planned != old {
            cx.emit(StepChanged);
        }
        cx.notify();
    }

    fn is_own(&self) -> bool {
        !StepModel::is_of_the_app(&self.planned.model.id)
    }

    fn picks(&self) -> Vec<Pick> {
        let gives = self.planned.model.gives;
        let is_shared = !self.alone && matches!(gives, Gives::Code | Gives::Steps);
        let back = self.back().is_some();
        [
            (Pick::Agent, true),
            (Pick::Gives, self.is_own()),
            (Pick::Model, true),
            (Pick::Effort, true),
            (Pick::Workers, is_shared),
            (Pick::Back, !self.before.is_empty()),
            (Pick::Max, back),
        ]
        .into_iter()
        .filter_map(|(pick, shows)| shows.then_some(pick))
        .collect()
    }

    /// The name of the step that runs again when this one finds a problem.
    fn back(&self) -> Option<&str> {
        let back = self.planned.back.as_ref()?;
        self.before.iter().find(|(id, _)| id == back).map(|(_, name)| name.as_str())
    }

    fn now(&self, pick: Pick, cx: &App) -> (&'static str, String) {
        let model = &self.planned.model;
        let named = |values: &[(u32, &'static str)], value: u32| {
            values
                .iter()
                .find(|(known, _)| *known == value)
                .map_or_else(|| value.to_string(), |(_, name)| (*name).into())
        };
        match pick {
            Pick::Agent => ("Agent", self.doer(cx).name),
            Pick::Gives => {
                let found = GIVES.iter().find(|(gives, _)| *gives == model.gives);
                ("It gives", found.map_or("A page to read", |(_, name)| name).into())
            }
            Pick::Model => ("Model", self.model_now(cx)),
            Pick::Effort => ("Effort", self.effort_now(cx)),
            Pick::Workers => ("At the same time", named(&WORKERS, self.planned.workers)),
            Pick::Back => {
                ("If something is wrong", self.back().map_or("Only tells you".into(), |name| format!("Back to {name}")))
            }
            Pick::Max => ("Times at most", if self.planned.max == 0 { LOOPS } else { self.planned.max }.to_string()),
        }
    }

    fn model_now(&self, cx: &App) -> String {
        let models = &cx.replica().claude.models;
        match &self.planned.model.model {
            Some(own) => models::name(Some(own), models),
            None => self.model_of_profile(cx),
        }
    }

    fn model_of_profile(&self, cx: &App) -> String {
        let profile = self.doer(cx);
        let settings = &cx.replica().settings.claude;
        let id = profile.model.as_deref().or(settings.model.as_deref());
        format!("{}, from its profile", models::name(id, &cx.replica().claude.models))
    }

    fn effort_now(&self, cx: &App) -> String {
        match self.planned.model.effort {
            Some(own) => words::effort(Some(own)).into(),
            None => self.effort_of_profile(cx),
        }
    }

    fn effort_of_profile(&self, cx: &App) -> String {
        let profile = self.doer(cx);
        format!("{}, from its profile", words::effort(profile.effort))
    }

    fn menu(&self, pick: Pick, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let set = move |change: Rc<dyn Fn(&mut PlannedStep)>| {
            let this = this.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.edit(|planned| change(planned), cx));
            }
        };
        let planned = &self.planned;
        let model = &planned.model;
        match pick {
            Pick::Agent => {
                let profiles = cx.replica().settings.crew.profiles(self.workspace.as_ref());
                let doer = self.doer(cx).id;
                profiles.into_iter().fold(Menu::new("step-agents").width(300.), |menu, profile| {
                    let (id, face) = (profile.id.clone(), crew::face(&profile).size(18.));
                    menu.item(profile.name, set(Rc::new(move |planned| planned.model.profile.clone_from(&id))))
                        .lead(face)
                        .detail(profile.does)
                        .checked(profile.id == doer)
                })
            }
            Pick::Gives => GIVES.iter().fold(Menu::new("step-gives").width(210.), |menu, (gives, name)| {
                let gives = *gives;
                menu.item(*name, set(Rc::new(move |planned| planned.model.gives = gives))).checked(gives == model.gives)
            }),
            Pick::Model => {
                let first = Menu::new("step-models")
                    .width(280.)
                    .item(self.model_of_profile(cx), set(Rc::new(|planned| planned.model.model = None)))
                    .checked(model.model.is_none());
                let chosen = model.model.as_deref();
                models::offered(&cx.replica().claude.models, chosen, false).into_iter().fold(first, |menu, offered| {
                    let value = offered.value.clone();
                    menu.item(
                        offered.name.clone(),
                        set(Rc::new(move |planned| planned.model.model = Some(value.clone()))),
                    )
                    .checked(chosen.is_some_and(|chosen| offered.is(chosen)))
                })
            }
            Pick::Effort => {
                let first = Menu::new("step-efforts")
                    .width(240.)
                    .item(self.effort_of_profile(cx), set(Rc::new(|planned| planned.model.effort = None)))
                    .checked(model.effort.is_none());
                Effort::ALL.into_iter().fold(first, |menu, effort| {
                    menu.item(
                        words::effort(Some(effort)),
                        set(Rc::new(move |planned| planned.model.effort = Some(effort))),
                    )
                    .checked(model.effort == Some(effort))
                })
            }
            Pick::Workers => WORKERS.iter().fold(Menu::new("step-workers").width(210.), |menu, (count, name)| {
                let count = *count;
                menu.item(*name, set(Rc::new(move |planned| planned.workers = count))).checked(planned.workers == count)
            }),
            Pick::Back => {
                let first = Menu::new("step-back")
                    .width(240.)
                    .item("Only tells you", set(Rc::new(|planned| planned.back = None)))
                    .checked(self.back().is_none());
                self.before.iter().fold(first, |menu, (id, name)| {
                    let to = id.clone();
                    menu.item(format!("Back to {name}"), set(Rc::new(move |planned| planned.back = Some(to.clone()))))
                        .checked(planned.back.as_ref() == Some(id))
                })
            }
            Pick::Max => {
                let now = if planned.max == 0 { LOOPS } else { planned.max };
                TIMES.iter().fold(Menu::new("step-times").width(210.), |menu, (times, name)| {
                    let times = *times;
                    menu.item(*name, set(Rc::new(move |planned| planned.max = times))).checked(now == times)
                })
            }
        }
    }

    fn choice(&self, pick: Pick, cx: &mut Context<Self>) -> AnyElement {
        let (name, now) = self.now(pick, cx);
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.menu = if this.menu == Some(pick) { None } else { Some(pick) };
            cx.notify();
        });
        let menu = (self.menu == Some(pick)).then(|| {
            let this = cx.weak_entity();
            floating(Place::BelowRight, self.menu(pick, cx), move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                });
            })
        });
        with_menu(choice_line(("step-pick", pick as usize), name, now, toggle, cx), menu).into_any_element()
    }
}

impl Focusable for StepForm {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.prompt.focus_handle(cx)
    }
}

impl Render for StepForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Profile { id, name: by, .. } = self.doer(cx);
        let choices: Vec<_> = self.picks().into_iter().map(|pick| self.choice(pick, cx)).collect();
        let open = text_link("open-profile", "Open its profile", None, cx).on_click(go(Target::Profile(id)));
        let signs = self.is_own().then(|| {
            let now = self.planned.model.sign;
            let this = cx.weak_entity();
            let pick = move |at: usize, _: &mut Window, cx: &mut App| {
                let Some((sign, _)) = SIGNS.get(at).copied() else { return };
                let _ = this.update(cx, |this, cx| this.edit(|planned| planned.model.sign = sign, cx));
            };
            icon_picker(SIGNS.iter().map(|(sign, name)| (crew::sign(*sign), (*name).into(), *sign == now)), pick, cx)
        });
        step_form(
            prompt_box(&self.prompt, format!("What {by} must do"), window, cx),
            format!("{by} also has its own prompt."),
            open,
            choice_grid(choices),
            signs,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_has_its_own_text_or_the_one_of_the_app() {
        let tasks: Tasks = Rc::new([("plan".to_string(), "Write the plan".to_string())].into());
        let model = |prompt: &str| StepModel { id: "plan".into(), prompt: prompt.into(), ..Default::default() };
        assert_eq!(task_of(&model(" "), &tasks), "Write the plan");
        assert_eq!(task_of(&model("Only the search"), &tasks), "Only the search");
    }

    #[test]
    fn each_icon_shows_once() {
        let mut signs: Vec<_> = SIGNS.iter().map(|(sign, _)| *sign).collect();
        signs.dedup();
        assert_eq!(signs.len(), 16);
    }
}
