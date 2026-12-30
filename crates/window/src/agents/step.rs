//! The page of a step: what its agent must do, and the lists that have it.

use super::{
    Shown,
    sheet::{self, Kept, Open},
};
use crate::{
    client::{Ask as _, News},
    crew, go,
    tickets::step_form::{StepChanged, StepForm},
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{StepModel, replica::Touch};
use ui::prelude::*;

pub struct StepPage {
    kept: Kept<StepModel>,
    /// No work uses it yet, so its id follows its name.
    fresh: bool,
    name: Entity<InputState>,
    form: (Entity<StepForm>, Subscription),
    /// The text of the app, for a copy of the step.
    text: String,
    save: Task<()>,
    _read: Task<()>,
    _heard: [Subscription; 3],
}

impl EventEmitter<Open> for StepPage {}

impl StepPage {
    pub fn new(step: StepModel, fresh: bool, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let name = sheet::line("Name of the step", &step.name, window, cx);
        cx.new(|cx| {
            let heard = [
                cx.subscribe(&name, |this: &mut Self, name, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = name.read(cx).value().trim().to_string();
                        this.typed(|step| step.name = text, cx);
                    }
                }),
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news: &News, window, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
                        this.hear(window, cx);
                    }
                }),
                cx.on_release(Self::leave),
            ];
            let text = sheet::app_text(StepModel::is_of_the_app(&step.id), format!("step_{}", step.id), cx);
            let read = cx.spawn(async move |this, cx| {
                let text = text.await;
                let _ = this.update(cx, |this: &mut Self, _| this.text = text);
            });
            Self {
                form: Self::form_of(&step, window, cx),
                kept: Kept::new(step, fresh),
                fresh,
                name,
                text: String::new(),
                save: Task::ready(()),
                _read: read,
                _heard: heard,
            }
        })
    }

    fn form_of(step: &StepModel, window: &mut Window, cx: &mut Context<Self>) -> (Entity<StepForm>, Subscription) {
        let form = StepForm::for_model(step.clone(), window, cx);
        let changed = cx.subscribe(&form, |this: &mut Self, form, _: &StepChanged, cx| {
            let changed = form.read(cx).planned(cx).model;
            this.typed(
                |step| {
                    let (id, name, stop) = (step.id.clone(), step.name.clone(), step.stop);
                    *step = StepModel { id, name, stop, ..changed };
                },
                cx,
            );
        });
        (form, changed)
    }

    pub fn id(&self) -> &str {
        &self.kept.now.id
    }

    fn is_own(&self) -> bool {
        !StepModel::is_of_the_app(self.id())
    }

    fn shown_name(&self) -> String {
        if self.kept.now.name.is_empty() { "New step".into() } else { self.kept.now.name.clone() }
    }

    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let step = self.kept.now.clone();
        sheet::set_line(&self.name, &step.name, window, cx);
        self.form = Self::form_of(&step, window, cx);
        cx.notify();
    }

    fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match cx.replica().settings.crew.step(self.id()) {
            Some(step) => {
                if self.kept.hear(step) {
                    self.fill(window, cx);
                }
            }
            None if !self.kept.waits() => cx.emit(Open::Gone),
            None => {}
        }
        cx.notify();
    }

    fn typed(&mut self, change: impl FnOnce(&mut StepModel), cx: &mut Context<Self>) {
        change(&mut self.kept.now);
        self.save = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(sheet::TYPING).await;
            let _ = this.update(cx, Self::send);
        });
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let old = self.kept.now.id.clone();
        self.keep(cx);
        if self.id() != old {
            cx.emit(Open::Renamed(Shown::Step(self.id().into())));
        }
    }

    fn keep(&mut self, cx: &mut App) {
        let Some(step) = self.kept.take() else { return };
        let named = self.fresh && !step.name.is_empty();
        let mut id = step.id.clone();
        sheet::change(cx, |crew| {
            crew.keep_step(step.clone());
            if named {
                id = crew.name_step(&step.id, &step.name);
            }
        });
        self.kept.both(|step| step.id.clone_from(&id));
    }

    /// The page goes away with what the user wrote last. A new step that has nothing goes with it.
    fn leave(&mut self, cx: &mut App) {
        let StepModel { name, prompt, id, .. } = &self.kept.now;
        let is_listed = !cx.settings().crew.lists_of(id).is_empty();
        if self.fresh && name.is_empty() && prompt.is_empty() && !is_listed {
            sheet::change(cx, |crew| crew.drop_step(id));
        } else {
            self.keep(cx);
        }
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = StepModel::all_of_the_app().into_iter().find(|first| first.id == self.id());
        let Some(first) = first else { return };
        self.keep(cx);
        let undo = sheet::undo(None, cx);
        go::tell(format!("{} is as it came", first.name), Some(("Undo", undo)), window, cx);
        self.kept.now = first;
        self.send(cx);
        self.fill(window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(cx);
        let id = self.id().to_string();
        let undo = sheet::undo(Some(Shown::Step(id.clone())), cx);
        go::tell(format!("{} deleted", self.shown_name()), Some(("Undo", undo)), window, cx);
        sheet::change(cx, |crew| crew.drop_step(&id));
        self.fresh = false;
        self.kept.forget();
        cx.emit(Open::Show(Shown::List(cx.replica().settings.crew.first_list().id)));
    }

    fn copy(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let step = self.kept.now.clone();
        let prompt = if step.prompt.is_empty() { self.text.clone() } else { step.prompt.clone() };
        let name = format!("{} 2", self.shown_name());
        cx.emit(Open::NewStep(Box::new(StepModel { name, prompt, ..step })));
    }

    /// Puts the step in a list or takes it out. The message says where it is now.
    fn enlist(&mut self, list: &str, name: &str, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(cx);
        let step = self.kept.now.clone();
        let undo = sheet::undo(None, cx);
        let mut next = None;
        sheet::change(cx, |crew| {
            if on {
                next = crew.enlist(list, &step);
            } else {
                crew.delist(list, &step.id);
            }
        });
        let text = match (on, next) {
            (true, Some(next)) => format!("{} is in {name}, before {}", self.shown_name(), next.name),
            (true, None) => format!("{} is in {name}, at the end", self.shown_name()),
            (false, _) => format!("{} is out of {name}", self.shown_name()),
        };
        go::tell(text, Some(("Undo", undo)), window, cx);
        cx.notify();
    }

    fn chips(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let lists = cx.replica().settings.crew.lists();
        let chips = lists.into_iter().map(|list| {
            let on = list.steps.iter().any(|listed| listed.step == self.id());
            let chip = ListChip::new(SharedString::from(format!("in-{}", list.id)), list.name.clone(), on);
            chip.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.enlist(&list.id, &list.name, !on, window, cx);
            }))
            .into_any_element()
        });
        chips.collect()
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let is_own = self.is_own();
        let copy = Button::new("copy-step", "Duplicate").on_click(cx.listener(Self::copy)).into_any_element();
        let is_changed = !is_own && !StepModel::all_of_the_app().contains(&self.kept.now);
        let reset = is_changed.then(|| {
            let reset = cx.listener(|this, _: &ClickEvent, window, cx| this.reset(window, cx));
            Button::new("reset-step", "Back to the original").quiet().on_click(reset).into_any_element()
        });
        let delete = is_own.then(|| {
            let delete = cx.listener(|this, _: &ClickEvent, window, cx| this.delete(window, cx));
            Button::new("delete-step", "Delete").quiet().on_click(delete).into_any_element()
        });
        sheet_foot([copy], reset.into_iter().chain(delete), cx)
    }
}

impl Focusable for StepPage {
    /// A new step starts with its name.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.kept.now.name.is_empty() { self.name.focus_handle(cx) } else { self.form.0.focus_handle(cx) }
    }
}

impl Render for StepPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.step").entered();
        let step = self.kept.now.clone();
        let by = crew::doer(&step, None, cx);
        let this = cx.weak_entity();
        let stop = move |on: bool, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.kept.now.stop = on;
                this.send(cx);
                cx.notify();
            });
        };
        let face = crew::face(&by).size(18.).into_any_element();
        let parts = [
            sheet_head(
                step_tile(crew::sign(step.sign), cx),
                name_field(&self.name, "Name of the step", window, cx),
                None,
            )
            .into_any_element(),
            sheet_title(format!("What {} must do", by.name), Some(face), cx).into_any_element(),
            self.form.0.clone().into_any_element(),
            sheet_choices(switch_line("stop-after", "Stop for me after it", step.stop, stop, cx)).into_any_element(),
            sheet_title("In these lists", None, cx).into_any_element(),
            sheet_chips(self.chips(cx)).into_any_element(),
            self.foot(cx).into_any_element(),
        ];
        sheet_page("step-page", "Step", parts)
    }
}
