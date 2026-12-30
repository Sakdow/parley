//! The steps that did not start: the user changes them, moves them, adds some and removes some.

use super::{StepsView, say};
use crate::{
    agents::step_text,
    client::Ask as _,
    crew,
    go::{self, Then},
    tickets::step_form::{StepChanged, StepForm},
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, CrewSettings, Gives, PlannedStep, StepModel, StepState, Work, WorkStep};
use std::time::Duration;
use ui::prelude::*;

/// A text changes with each key. The engine gets it when the user stops.
const PAUSE: Duration = Duration::from_millis(400);
/// The step that the others go back to when they find a problem.
const CODE: &str = "code";

/// The step on the screen, while the user changes it.
pub struct Edited {
    key: String,
    /// The stop is a switch of the page, not of the form.
    stop: bool,
    name: Entity<InputState>,
    form: Entity<StepForm>,
    /// The engine does not have the last change yet.
    saving: Option<Task<()>>,
    _heard: [Subscription; 2],
}

/// The user has this step in their steps. It can have another id there, and the stop is of this work only.
fn is_kept(step: &StepModel, crew: &CrewSettings) -> bool {
    // A step without its own text has the one of the app, and the copy in the settings has that text.
    let has_text = !step.prompt.trim().is_empty();
    let bare = |step: &StepModel| StepModel {
        id: String::new(),
        name: say::name(&step.name),
        prompt: if has_text { step.prompt.clone() } else { String::new() },
        stop: false,
        ..step.clone()
    };
    let step = bare(step);
    crew.steps().iter().any(|known| bare(known) == step)
}

/// The places of the steps that did not start.
fn waiting(work: &Work) -> impl Iterator<Item = &WorkStep> {
    work.steps.iter().filter(|step| step.state == StepState::Waiting)
}

impl StepsView {
    /// Makes the form of the step on the screen, when it did not start. The steps of an ended work do not change.
    pub(super) fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let step = self.at(cx).filter(|step| step.state == StepState::Waiting).cloned();
        let Some((step, work)) = step.zip(self.shown(cx).filter(|work| !work.is_done()).cloned()) else {
            self.edited = None;
            return;
        };
        if self.edited.as_ref().is_some_and(|edited| edited.key == step.key) {
            return;
        }
        let index = waiting(&work).position(|other| other.key == step.key).unwrap_or_default();
        let Some(planned) = work.planned().into_iter().nth(index) else { return };
        let before = work.steps.iter().take_while(|other| other.key != step.key);
        let before = before.map(|other| (other.model.id.clone(), say::name(&other.model.name))).collect();
        let is_new = planned.model.name.is_empty();
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Name of the step").default_value(planned.model.name.clone())
        });
        if is_new {
            name.focus_handle(cx).focus(window, cx);
        }
        let stop = planned.model.stop;
        let form = StepForm::new(planned, before, Some(work.workspace.clone()), window, cx);
        let heard = [
            cx.subscribe(&form, |this: &mut Self, _, _: &StepChanged, cx| this.keep_soon(cx)),
            cx.subscribe(&name, |this: &mut Self, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.keep_soon(cx);
                }
            }),
        ];
        self.edited = Some(Edited { key: step.key, stop, name, form, saving: None, _heard: heard });
    }

    fn keep_soon(&mut self, cx: &mut Context<Self>) {
        let wait = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| this.keep_now(cx));
        });
        if let Some(edited) = &mut self.edited {
            edited.saving = Some(wait);
        }
        cx.notify();
    }

    /// The step as the user wrote it.
    fn written(&self, cx: &App) -> Option<PlannedStep> {
        let edited = self.edited.as_ref()?;
        let mut planned = edited.form.read(cx).planned(cx);
        planned.model.name = edited.name.read(cx).value().trim().to_string();
        planned.model.stop = edited.stop;
        Some(planned)
    }

    /// Sends the change that waits. The steps keep their order, so the page keeps its tab.
    pub(super) fn keep_now(&mut self, cx: &mut App) {
        let Some(edited) = self.edited.as_mut() else { return };
        if edited.saving.take().is_none() {
            return;
        }
        let key = edited.key.clone();
        let Some(mut steps) = self.with_written(&key, cx) else { return };
        let work = self.work.clone();
        for step in &mut steps {
            step.model.name = step.model.name.trim().to_string();
        }
        cx.command(Command::PlanSteps { work, steps });
    }

    /// The steps that did not start, with what the user wrote and did not send.
    fn with_written(&self, key: &str, cx: &App) -> Option<Vec<PlannedStep>> {
        let work = self.shown(cx)?;
        let mut steps = work.planned();
        let index = waiting(work).position(|step| step.key == key)?;
        if let Some(written) = self.written(cx).filter(|_| self.edited.as_ref().is_some_and(|edited| edited.key == key))
        {
            // The words that the user sent for the step are not in the form.
            let step = steps.get_mut(index)?;
            *step = PlannedStep { notes: std::mem::take(&mut step.notes), ..written };
        }
        Some(steps)
    }

    /// Sends the new steps, and says it with a way back.
    fn arrange(
        &mut self,
        steps: Vec<PlannedStep>,
        show: Option<usize>,
        said: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let work = self.work.clone();
        let old = self.shown(cx).map(Work::planned).unwrap_or_default();
        self.wanted = show;
        if show.is_none() {
            self.picked = None;
        }
        self.edited = None;
        cx.command(Command::PlanSteps { work: work.clone(), steps });
        if let Some(said) = said {
            let undo = Then::send(Command::PlanSteps { work, steps: old });
            go::tell(said, Some(("Undo", undo)), window, cx);
        }
    }

    /// The place of a new step among those that did not start: after the one on the screen, or first when that one
    /// started already.
    fn place_of_new(&self, cx: &App) -> usize {
        let place = self.at(cx).zip(self.shown(cx));
        place.and_then(|(at, work)| waiting(work).position(|step| step.key == at.key)).map_or(0, |at| at + 1)
    }

    /// The step that a new one comes after.
    fn before_new<'a>(&self, cx: &'a App) -> Option<&'a WorkStep> {
        let work = self.shown(cx)?;
        let started = work.steps.iter().rfind(|step| step.state != StepState::Waiting);
        self.place_of_new(cx).checked_sub(1).and_then(|before| waiting(work).nth(before)).or(started)
    }

    fn add(&mut self, model: StepModel, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = false;
        let Some(work) = self.shown(cx) else { return };
        let at = self.place_of_new(cx);
        let name = say::name(&model.name);
        let said = match self.before_new(cx) {
            Some(before) => format!("{name} comes after {}", say::name(&before.model.name)),
            None => format!("{name} comes first"),
        };
        let has_code = work.steps.iter().any(|step| step.model.id == CODE);
        let back = (model.gives == Gives::Problems && has_code).then(|| CODE.to_string());
        let mut steps = self.steps_now(cx);
        let step = PlannedStep { model, back, max: 0, workers: 0, notes: Vec::new() };
        steps.insert(at.min(steps.len()), step);
        self.arrange(steps, Some(at), Some(said), window, cx);
    }

    fn steps_now(&self, cx: &App) -> Vec<PlannedStep> {
        let edited = self.edited.as_ref().and_then(|edited| self.with_written(&edited.key, cx));
        edited.or_else(|| Some(self.shown(cx)?.planned())).unwrap_or_default()
    }

    pub(super) fn add_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.adding = !this.adding;
            cx.notify();
        });
        let button = Button::icon("add-step", Icon::Plus, "Add a step").selected(self.adding).on_click(toggle);
        let menu = self.adding.then(|| {
            let this = cx.weak_entity();
            let close = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.adding = false;
                    cx.notify();
                });
            };
            floating(Place::Below, self.add_menu(cx), close)
        });
        with_menu(button, menu).into_any_element()
    }

    fn add_menu(&self, cx: &mut Context<Self>) -> Menu {
        let settings = &cx.replica().settings.crew;
        let new = StepModel { id: settings.new_id(""), profile: "writer".into(), ..StepModel::default() };
        let known = settings.steps().into_iter().filter(|step| step.gives != Gives::Steps);
        let this = cx.weak_entity();
        let add = |model: StepModel| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.add(model.clone(), window, cx));
            }
        };
        let title = match self.before_new(cx) {
            Some(before) => format!("Add a step after {}", say::name(&before.model.name)),
            None => "Add the first step".into(),
        };
        let first = Menu::new("steps-to-add").width(260.).title(title).item("New step", add(new));
        let first = first.icon(Icon::Plus).detail("You write what it does");
        known.enumerate().fold(first, |menu, (index, step)| {
            let (sign, by) = (crew::sign(step.sign), crew::name_of(&step.profile, cx));
            let menu = menu.item(step.name.clone(), add(step)).icon(sign).detail(by);
            if index == 0 { menu.apart() } else { menu }
        })
    }

    /// The page of a step that did not start.
    pub(super) fn later(&mut self, step: &WorkStep, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((work, edited)) = self.shown(cx).zip(self.edited.as_ref()) else {
            return result_none("no-result", "It did not start.", cx).into_any_element();
        };
        let at = work.steps.iter().position(|other| other.key == step.key).unwrap_or_default();
        let index = waiting(work).position(|other| other.key == step.key).unwrap_or_default();
        let last = waiting(work).count().saturating_sub(1);
        let when = match at.checked_sub(1).and_then(|before| work.steps.get(before)) {
            Some(before) => format!("It starts after {}. You can still change it.", say::name(&before.model.name)),
            None => "It starts first. You can still change it.".into(),
        };
        let is_kept = is_kept(&step.model, &cx.replica().settings.crew);
        let act = |id: &'static str, name: &'static str, act: Act, cx: &mut Context<Self>| {
            Button::new(id, name)
                .quiet()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.act(act, index, window, cx)))
        };
        let buttons = [
            (index > 0).then(|| act("step-earlier", "Do it earlier", Act::Earlier, cx)),
            (index < last).then(|| act("step-later", "Do it later", Act::Later, cx)),
            Some(act("step-copy", "Duplicate", Act::Copy, cx)),
            (!is_kept).then(|| act("step-keep", "Keep in my steps", Act::Keep, cx)),
            Some(act("step-remove", "Remove", Act::Remove, cx)),
        ];
        let buttons: Vec<Button> = buttons.into_iter().flatten().collect();
        let this = cx.weak_entity();
        let stop = switch_line(
            "step-stop",
            "Stop for me after it",
            edited.stop,
            move |on, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    if let Some(edited) = &mut this.edited {
                        edited.stop = on;
                    }
                    this.keep_soon(cx);
                });
            },
            cx,
        );
        let parts = [
            name_field(&edited.name, "Name of the step", window, cx).into_any_element(),
            result_note(when, cx).into_any_element(),
            result_part(edited.form.clone()).into_any_element(),
            stop.mt(px(8.)).text_color(cx.colors().text_soft).into_any_element(),
            // The words of the quiet buttons start where the other texts start.
            button_line(buttons).ml(px(-10.)).gap(px(2.)).mt(px(10.)).into_any_element(),
        ];
        result_page("step-later-page", parts).into_any_element()
    }

    fn act(&mut self, act: Act, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let mut steps = self.steps_now(cx);
        let Some(step) = steps.get(index).cloned() else { return };
        let name = say::name(&step.model.name);
        match act {
            Act::Earlier | Act::Later => {
                let to = if matches!(act, Act::Earlier) { index.saturating_sub(1) } else { index + 1 };
                if to < steps.len() {
                    steps.swap(index, to);
                    self.arrange(steps, Some(to), None, window, cx);
                }
            }
            Act::Copy => {
                let copy = StepModel { name: format!("{name} 2"), ..step.model.clone() };
                steps.insert(index + 1, PlannedStep { model: copy, notes: Vec::new(), ..step });
                self.arrange(steps, Some(index + 1), Some(format!("{name} 2 comes after {name}")), window, cx);
            }
            Act::Remove => {
                steps.remove(index);
                self.arrange(steps, None, Some(format!("{name} removed")), window, cx);
            }
            Act::Keep if is_kept(&step.model, &cx.settings().crew) => {}
            Act::Keep => {
                let text = step_text(&step.model, cx);
                cx.spawn_in(window, async move |_, cx| {
                    let text = text.await;
                    let prompt = if step.model.prompt.trim().is_empty() { text } else { step.model.prompt.clone() };
                    let model = StepModel { name, prompt, ..step.model };
                    let _ = cx.update(|window, cx| keep(model, window, cx));
                })
                .detach();
            }
        }
    }
}

/// Puts the step in the settings of the user, with its own id when it changes one that is there.
fn keep(step: StepModel, window: &mut Window, cx: &mut App) {
    let mut settings = cx.settings().clone();
    let undo = Then::send(Command::UpdateSettings(settings.clone().into()));
    let id = match settings.crew.step(&step.id) {
        Some(_) => settings.crew.new_id(&step.name),
        None => step.id.clone(),
    };
    let said = format!("{} is in your steps", step.name);
    settings.crew.keep_step(StepModel { id, ..step });
    cx.command(Command::UpdateSettings(settings.into()));
    go::tell(said, Some(("Undo", undo)), window, cx);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    Earlier,
    Later,
    Copy,
    Keep,
    Remove,
}
