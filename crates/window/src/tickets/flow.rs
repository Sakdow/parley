//! The editor of the steps of a work, before it starts, and of the steps of a list.

use super::step_form::{StepChanged, StepForm, Tasks, read_tasks, task_of};
use crate::{
    agents::step_text,
    client::Ask as _,
    crew,
    go::{self, Then},
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, Gives, LOOPS, PlannedStep, Settings, StepModel, WorkspaceId};
use ui::prelude::*;

/// Below this width of the window, the cards have little room.
const TIGHT: f32 = 1120.;
/// The step that the others go back to when they find a problem.
const CODE: &str = "code";

/// The user changed the steps.
pub struct FlowChanged;

/// The step whose form shows.
struct Opened {
    at: usize,
    name: Entity<InputState>,
    form: Entity<StepForm>,
    _heard: [Subscription; 2],
}

pub struct FlowEditor {
    steps: Vec<PlannedStep>,
    workspace: Option<WorkspaceId>,
    tasks: Tasks,
    open: Option<Opened>,
    /// The place of the step that the open menu adds.
    adding: Option<usize>,
    /// The cards are beside the lists, and not on a page of their own.
    pub is_beside: bool,
    focus: FocusHandle,
    _read: Task<()>,
}

impl EventEmitter<FlowChanged> for FlowEditor {}

impl FlowEditor {
    pub fn new(steps: Vec<PlannedStep>, workspace: Option<WorkspaceId>, _: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let tasks = read_tasks(cx);
            let read = cx.spawn(async move |this, cx| {
                let tasks = tasks.await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.tasks = tasks;
                    cx.notify();
                });
            });
            let (tasks, focus) = (Tasks::default(), cx.focus_handle());
            Self { steps, workspace, tasks, open: None, adding: None, is_beside: false, focus, _read: read }
        })
    }

    pub fn steps(&self) -> &[PlannedStep] {
        &self.steps
    }

    /// Shows other steps, such as the ones of another list.
    pub fn set(&mut self, steps: Vec<PlannedStep>, cx: &mut Context<Self>) {
        if self.steps != steps {
            (self.steps, self.open, self.adding) = (steps, None, None);
            cx.notify();
        }
    }

    /// Opens the menu that adds a step at the end.
    pub fn ask_step(&mut self, cx: &mut Context<Self>) {
        self.adding = Some(self.steps.len());
        cx.notify();
    }

    /// Puts other steps in place of these. With `open`, the form of one of them shows.
    fn put(&mut self, steps: Vec<PlannedStep>, open: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.steps = steps;
        (self.open, self.adding) = (None, None);
        // The button or the field with the keyboard goes away with its card.
        self.focus.focus(window, cx);
        if let Some(at) = open {
            self.open_at(at, window, cx);
        }
        cx.emit(FlowChanged);
        cx.notify();
    }

    fn open_at(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.steps.get(at).cloned() else { return };
        let before = self.steps.iter().take(at).map(|step| (step.model.id.clone(), name_of(&step.model))).collect();
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Name of the step").default_value(step.model.name.clone())
        });
        if step.model.name.is_empty() {
            name.focus_handle(cx).focus(window, cx);
        }
        let form = StepForm::new(step, before, self.workspace.clone(), window, cx);
        let heard = [
            cx.subscribe(&form, |this: &mut Self, _, _: &StepChanged, cx| this.write(cx)),
            cx.subscribe(&name, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.write(cx);
                }
            }),
        ];
        self.open = Some(Opened { at, name, form, _heard: heard });
        cx.notify();
    }

    /// Keeps what the user wrote in the open form.
    fn write(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.open else { return };
        let Some(step) = self.steps.get_mut(open.at) else { return };
        let mut planned = open.form.read(cx).planned(cx);
        planned.model.name = open.name.read(cx).value().trim().to_string();
        planned.model.stop = step.model.stop;
        if *step != planned {
            *step = planned;
            cx.emit(FlowChanged);
        }
        cx.notify();
    }

    fn toggle(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.open.take().map(|open| open.at);
        if was != Some(at) {
            self.open_at(at, window, cx);
        }
        cx.notify();
    }

    fn add(&mut self, at: usize, model: StepModel, window: &mut Window, cx: &mut Context<Self>) {
        let mut steps = self.steps.clone();
        let at = at.min(steps.len());
        let has_code = steps.iter().take(at).any(|step| step.model.id == CODE);
        let back = (model.gives == Gives::Problems && has_code).then(|| CODE.to_string());
        steps.insert(at, PlannedStep { model, back, max: 0, workers: 0, notes: Vec::new() });
        self.put(steps, Some(at), window, cx);
    }

    fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.open.as_ref().map(|open| open.at) else { return };
        let mut steps = self.steps.clone();
        let Some(step) = steps.get(at).cloned() else { return };
        match act {
            Act::Up | Act::Down => {
                let to = if act == Act::Up { at.saturating_sub(1) } else { at + 1 };
                if to < steps.len() {
                    steps.swap(at, to);
                    self.put(steps, Some(to), window, cx);
                }
            }
            Act::Copy => {
                let name = format!("{} 2", name_of(&step.model));
                let copy = StepModel { name, ..step.model.clone() };
                steps.insert(at + 1, PlannedStep { model: copy, notes: Vec::new(), ..step });
                self.put(steps, Some(at + 1), window, cx);
            }
            Act::Keep => {
                let text = step_text(&step.model, cx);
                cx.spawn_in(window, async move |this, cx| {
                    let text = text.await;
                    let _ = this.update_in(cx, |this, window, cx| this.keep(at, &step.model.id, text, window, cx));
                })
                .detach();
            }
            Act::Remove => {
                let old = self.steps.clone();
                steps.remove(at);
                self.put(steps, None, window, cx);
                let this = cx.weak_entity();
                let back = Then::run(move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.put(old.clone(), None, window, cx));
                });
                go::tell(format!("{} removed", name_of(&step.model)), Some(("Undo", back)), window, cx);
            }
        }
    }

    fn keep(&mut self, at: usize, id: &str, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let mut steps = self.steps.clone();
        let Some(step) = steps.get_mut(at).filter(|step| step.model.id == id) else { return };
        if step.model.prompt.trim().is_empty() {
            step.model.prompt = text;
        }
        let model = step.model.clone();
        let kept = keep(&model, cx.settings(), &mut steps, at);
        let back = Then::send(Command::UpdateSettings(cx.settings().clone().into()));
        cx.command(Command::UpdateSettings(kept.into()));
        go::tell(format!("{} is in your steps", name_of(&model)), Some(("Undo", back)), window, cx);
        self.put(steps, Some(at), window, cx);
    }

    fn ask(at: usize, cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |_, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.adding = Some(at);
                cx.notify();
            });
        }
    }

    fn add_menu(&self, at: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let crew = &cx.replica().settings.crew;
        let title = match at.checked_sub(1).and_then(|before| self.steps.get(before)) {
            Some(before) if at < self.steps.len() => format!("Add a step after {}", name_of(&before.model)),
            _ => "Add a step at the end".into(),
        };
        let this = cx.weak_entity();
        let add = |model: StepModel| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.add(at, model.clone(), window, cx));
            }
        };
        let new = StepModel { id: crew.new_id(""), profile: "writer".into(), ..StepModel::default() };
        let (own, app): (Vec<_>, Vec<_>) =
            crew.steps().into_iter().partition(|step| !StepModel::is_of_the_app(&step.id));
        let first = Menu::new("steps-to-add").width(250.).title(title).item("New step", add(new));
        let first = first.icon(Icon::Plus).detail("You write what it does");
        let menu = own.into_iter().chain(app).enumerate().fold(first, |menu, (index, step)| {
            let (sign, by) = (crew::sign(step.sign), crew::name_of(&step.profile, cx));
            let menu = menu.item(step.name.clone(), add(step)).icon(sign).detail(by);
            if index == 0 { menu.apart() } else { menu }
        });
        let close = cx.weak_entity();
        floating(Place::Below, menu, move |_, cx| {
            let _ = close.update(cx, |this, cx| {
                this.adding = None;
                cx.notify();
            });
        })
    }

    fn card(&self, at: usize, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let step = self.steps.get(at)?;
        let profile = crew::doer(&step.model, self.workspace.as_ref(), cx);
        let task = task_of(&step.model, &self.tasks);
        let text = task.lines().next().filter(|line| !line.is_empty()).unwrap_or("Say what it must do").to_string();
        let name = name_of(&step.model);
        let by = if profile.name == name { String::new() } else { profile.name.clone() };
        let stop = cx.listener(move |this, _: &ClickEvent, _, cx| {
            if let Some(step) = this.steps.get_mut(at) {
                step.model.stop = !step.model.stop;
                cx.emit(FlowChanged);
                cx.notify();
            }
        });
        let card = FlowCard::new(format!("step-{at}"), crew::face(&profile), name, by, text)
            .stops(step.model.stop, stop)
            .tight(self.is_beside && window.viewport_size().width < px(TIGHT))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.toggle(at, window, cx)));
        let Some(open) = self.open.as_ref().filter(|open| open.at == at) else { return Some(card.into_any_element()) };
        let act = |id: &'static str, name: &'static str, act: Act, cx: &mut Context<Self>| {
            Button::new(id, name)
                .quiet()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.act(act, window, cx)))
        };
        let is_kept = is_kept(&step.model, &cx.replica().settings);
        let acts = [
            (at > 0).then(|| act("step-up", "Move up", Act::Up, cx)),
            (at + 1 < self.steps.len()).then(|| act("step-down", "Move down", Act::Down, cx)),
            Some(act("step-copy", "Duplicate", Act::Copy, cx)),
            (!is_kept).then(|| act("step-keep", "Keep in my steps", Act::Keep, cx)),
        ];
        let foot = flow_foot(acts.into_iter().flatten(), act("step-remove", "Remove", Act::Remove, cx));
        Some(card.open(flow_name(&open.name, window, cx), open.form.clone(), foot).into_any_element())
    }

    /// The steps that go back to a step before them. An open card moves the others, so they show when all are closed.
    fn backs(&self) -> Vec<(usize, usize, SharedString)> {
        if self.open.is_some() {
            return Vec::new();
        }
        let back = |(at, step): (usize, &PlannedStep)| {
            let to = self.steps.iter().take(at).rposition(|other| Some(&other.model.id) == step.back.as_ref())?;
            let max = if step.max == 0 { LOOPS } else { step.max };
            Some((at, to, format!("{max} max").into()))
        };
        self.steps.iter().enumerate().filter_map(back).collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Up,
    Down,
    Copy,
    Keep,
    Remove,
}

pub fn name_of(model: &StepModel) -> String {
    if model.name.is_empty() { "New step".into() } else { model.name.clone() }
}

fn is_kept(model: &StepModel, settings: &Settings) -> bool {
    settings.crew.step(&model.id).is_some_and(|known| StepModel { stop: model.stop, ..known } == *model)
}

/// Puts the step in the settings of the user. A step that changes one of the app gets its own id, also in the steps
/// that go back to it.
fn keep(model: &StepModel, settings: &Settings, steps: &mut [PlannedStep], at: usize) -> Settings {
    let mut settings = settings.clone();
    let id = match settings.crew.step(&model.id) {
        Some(_) => settings.crew.new_id(&model.name),
        None => model.id.clone(),
    };
    let name = name_of(model);
    settings.crew.keep_step(StepModel { id: id.clone(), name: name.clone(), stop: false, ..model.clone() });
    for step in steps.iter_mut().skip(at + 1).filter(|step| step.back.as_ref() == Some(&model.id)) {
        step.back = Some(id.clone());
    }
    if let Some(step) = steps.get_mut(at) {
        (step.model.id, step.model.name) = (id, name);
    }
    settings
}

impl Focusable for FlowEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FlowEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.flow").entered();
        let count = self.steps.len();
        let mut rows = Vec::with_capacity(2 * count);
        for at in 0..count {
            rows.extend(self.card(at, window, cx));
            let menu = (self.adding == Some(at + 1) && at + 1 < count).then(|| self.add_menu(at + 1, cx));
            rows.push(flow_gap(at, Self::ask(at + 1, cx), menu, cx).into_any_element());
        }
        let last = Button::new("add-step", "Add a step").before(Icon::Plus).quiet().on_click(Self::ask(count, cx));
        let menu = (self.adding == Some(count)).then(|| self.add_menu(count, cx));
        let is_tight = window.viewport_size().width < px(TIGHT);
        flow_page(rows, self.backs(), with_menu(last, menu), is_tight, cx).track_focus(&self.focus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_that_the_user_keeps_gets_its_own_id() {
        let settings = Settings::default();
        let mut steps = settings.crew.planned(&settings.crew.first_list());
        let at = steps.iter().position(|step| step.model.id == CODE).unwrap();
        assert!(steps.iter().all(|step| is_kept(&step.model, &settings)));
        steps[at].model.prompt = "Write only the cart".into();
        let model = steps[at].model.clone();
        assert!(!is_kept(&model, &settings));
        let kept = keep(&model, &settings, &mut steps, at);
        assert_eq!(steps[at].model.id, "code-2");
        assert!(is_kept(&steps[at].model, &kept));
        let backs: Vec<_> = steps.iter().filter_map(|step| step.back.as_deref()).collect();
        assert_eq!(backs, ["code-2"], "the review still goes back to the same step");
    }
}
