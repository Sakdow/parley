//! The page of a list: its steps in their order, and whether a new ticket starts with it.

use super::{
    Shown,
    draw::copy_of,
    sheet::{self, Kept, Open},
};
use crate::{
    client::{Ask as _, News},
    go,
    tickets::flow::{FlowChanged, FlowEditor},
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{FIRST_LIST, Gives, PlannedStep, StepList, replica::Touch};
use ui::prelude::*;

pub struct ListPage {
    kept: Kept<StepList>,
    name: Entity<InputState>,
    steps: Entity<FlowEditor>,
    save: Task<()>,
    _heard: [Subscription; 4],
}

impl EventEmitter<Open> for ListPage {}

/// How long the list is and how many times it waits for the user.
pub fn sum_of(steps: &[PlannedStep]) -> String {
    let Some(first) = steps.first() else { return "No step yet".into() };
    if first.model.gives == Gives::Steps {
        return "Claude chooses the steps".into();
    }
    let stops = match steps.iter().filter(|step| step.model.stop).count() {
        0 => "never stops for you".into(),
        1 => "stops once for you".into(),
        times => format!("stops {times} times for you"),
    };
    format!("{}, {stops}", crate::words::count(steps.len(), "step"))
}

impl ListPage {
    pub fn new(list: StepList, fresh: bool, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let name = sheet::line("Name of the list", &list.name, window, cx);
        let planned = cx.replica().settings.crew.planned(&list);
        let steps = FlowEditor::new(planned, None, window, cx);
        steps.update(cx, |steps, _| steps.is_beside = true);
        cx.new(|cx| {
            let heard = [
                cx.subscribe(&name, |this: &mut Self, name, event: &InputEvent, cx| {
                    let text = name.read(cx).value().trim().to_string();
                    if matches!(event, InputEvent::Change) && !text.is_empty() {
                        this.typed(|list| list.name = text, cx);
                    }
                }),
                cx.subscribe(&steps, |this: &mut Self, steps, _: &FlowChanged, cx| {
                    let listed = cx.replica().settings.crew.listed(steps.read(cx).steps());
                    this.typed(|list| list.steps = listed, cx);
                }),
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news: &News, window, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
                        this.hear(window, cx);
                    }
                }),
                cx.on_release(|this: &mut Self, cx| this.keep(cx)),
            ];
            Self { kept: Kept::new(list, fresh), name, steps, save: Task::ready(()), _heard: heard }
        })
    }

    pub fn id(&self) -> &str {
        &self.kept.now.id
    }

    fn is_own(&self) -> bool {
        !StepList::is_of_the_app(self.id())
    }

    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.kept.now.clone();
        sheet::set_line(&self.name, &list.name, window, cx);
        let planned = cx.replica().settings.crew.planned(&list);
        self.steps.update(cx, |steps, cx| steps.set(planned, cx));
        cx.notify();
    }

    fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = cx.replica().settings.crew.lists().into_iter().find(|list| list.id == self.id());
        match list {
            Some(list) => {
                if self.kept.hear(list) {
                    self.fill(window, cx);
                }
            }
            None if !self.kept.waits() => cx.emit(Open::Gone),
            None => {}
        }
        cx.notify();
    }

    fn typed(&mut self, change: impl FnOnce(&mut StepList), cx: &mut Context<Self>) {
        change(&mut self.kept.now);
        self.save = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(sheet::TYPING).await;
            let _ = this.update(cx, |this, cx| this.keep(cx));
        });
        cx.notify();
    }

    fn keep(&mut self, cx: &mut App) {
        if let Some(list) = self.kept.take() {
            sheet::change(cx, |crew| crew.keep_list(list));
        }
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = StepList::all_of_the_app().into_iter().find(|first| first.id == self.id());
        let Some(first) = first else { return };
        self.keep(cx);
        let undo = sheet::undo(None, cx);
        go::tell(format!("{} is as it came", first.name), Some(("Undo", undo)), window, cx);
        self.kept.now = first;
        self.keep(cx);
        self.fill(window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(cx);
        let id = self.id().to_string();
        let undo = sheet::undo(Some(Shown::List(id.clone())), cx);
        go::tell(format!("{} deleted", self.kept.now.name), Some(("Undo", undo)), window, cx);
        sheet::change(cx, |crew| crew.drop_list(&id));
        self.kept.forget();
        cx.emit(Open::Show(Shown::List(FIRST_LIST.into())));
    }

    /// A new ticket always has a list, so the first one of the app takes the place of this one.
    fn start_with(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.kept.now.steps.is_empty() {
            return go::tell("Add a step first", None, window, cx);
        }
        if !on && self.id() == FIRST_LIST {
            return go::tell("Pick another list for the new tickets", None, window, cx);
        }
        self.keep(cx);
        let first = if on { self.id().to_string() } else { FIRST_LIST.into() };
        sheet::change(cx, |crew| crew.first = first);
        cx.notify();
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let is_own = self.is_own();
        let copy = cx.listener(|this, _: &ClickEvent, _, cx| {
            let copy = copy_of(Some(&this.kept.now), cx);
            cx.emit(Open::NewList(copy));
        });
        let copy = Button::new("copy-list", "Duplicate").on_click(copy).into_any_element();
        let is_changed = !is_own && !StepList::all_of_the_app().contains(&self.kept.now);
        let reset = is_changed.then(|| {
            let reset = cx.listener(|this, _: &ClickEvent, window, cx| this.reset(window, cx));
            Button::new("reset-list", "Back to the original").quiet().on_click(reset).into_any_element()
        });
        let delete = is_own.then(|| {
            let delete = cx.listener(|this, _: &ClickEvent, window, cx| this.delete(window, cx));
            Button::new("delete-list", "Delete").quiet().on_click(delete).into_any_element()
        });
        sheet_foot([copy], reset.into_iter().chain(delete), cx)
    }
}

impl Focusable for ListPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.is_own() { self.name.focus_handle(cx) } else { self.steps.focus_handle(cx) }
    }
}

impl Render for ListPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.step_list").entered();
        let list = &self.kept.now;
        let name = match self.is_own() {
            true => name_field(&self.name, "Name of the list", window, cx),
            false => sheet_name(list.name.clone(), cx),
        };
        let is_first = cx.replica().settings.crew.first_list().id == list.id;
        let this = cx.weak_entity();
        let start = move |on: bool, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.start_with(on, window, cx));
        };
        let start = switch_line("new-tickets", "A new ticket starts with this list", is_first, start, cx);
        let sum = sum_of(self.steps.read(cx).steps());
        let parts = [
            name.into_any_element(),
            sheet_sum(sum, cx).into_any_element(),
            sheet_choices(start).into_any_element(),
            sheet_choices(self.steps.clone()).into_any_element(),
            self.foot(cx).into_any_element(),
        ];
        sheet_page("list-page", "List of steps", parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::CrewSettings;

    #[test]
    fn a_list_says_how_many_times_it_waits() {
        let crew = CrewSettings::default();
        let sums: Vec<String> = crew.lists().iter().map(|list| sum_of(&crew.planned(list))).collect();
        let expected = [
            "Claude chooses the steps",
            "5 steps, stops 2 times for you",
            "3 steps, stops once for you",
            "2 steps, stops once for you",
        ];
        assert_eq!(sums, expected);
        assert_eq!(sum_of(&[]), "No step yet");
    }
}
