//! One step of a work in its conversation: its task, its messages, and what the message box says above the message.

use super::ThreadView;
pub use super::pieces::Shows;
use crate::{client::Ask as _, crew};
use protocol::{Work, WorkStep};
use std::rc::Rc;
use ui::prelude::*;

/// What the message box shows above the message.
pub type Lead = Rc<dyn Fn(&mut App) -> Option<AnyElement>>;

pub type OpenStep = Rc<dyn Fn(&str, &mut Window, &mut App)>;

#[derive(Clone)]
pub struct Part {
    pub shows: Shows,
    /// Claude is in this part, so its questions show in it.
    pub here: bool,
    /// The help text of the message box.
    pub hint: SharedString,
    /// What the step must do.
    pub task: SharedString,
    pub lead: Lead,
    /// Opens the tab of a step, by its key.
    pub open: OpenStep,
}

/// The key of the task card among what the user opened. No turn has it.
const TASK: (u32, u32) = (u32::MAX, u32::MAX);

impl ThreadView {
    pub fn set_part(&mut self, part: Part, cx: &mut Context<Self>) {
        let old = self.part.replace(part).map(|old| old.shows);
        let moved = old.as_ref() != self.part.as_ref().map(|part| &part.shows);
        if moved && !self.composer.read(cx).is_blank(cx) {
            let first = self.addressed.take().or(old);
            self.addressed = first.filter(|first| self.part.as_ref().is_none_or(|part| part.shows != *first));
        }
        self.refresh(cx);
        if moved {
            self.list.set_follow_mode(FollowMode::Tail);
            self.list.scroll_to_end();
        }
    }

    /// The part that the message is for, when the user looks at another one. Its step can leave the work.
    pub(super) fn elsewhere(&self, cx: &App) -> Option<&Shows> {
        self.addressed.as_ref().filter(|shows| match shows {
            Shows::Step(key) => self.own_work(cx).is_some_and(|work| work.step(key).is_some()),
            Shows::All | Shows::Ticket => true,
        })
    }

    /// An empty box is for the part on the screen.
    pub(super) fn message_changed(&mut self, cx: &mut Context<Self>) {
        if self.composer.read(cx).is_blank(cx) && self.addressed.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn address_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.addressed = None;
        self.composer.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// Says where a message goes when it is not for the part on the screen.
    pub(super) fn address(&self, cx: &mut Context<Self>) -> Option<Banner> {
        let text: SharedString = match self.elsewhere(cx)? {
            Shows::Step(key) => format!("For the step {}", self.own_work(cx)?.step(key)?.model.name).into(),
            Shows::Ticket => "For the ticket".into(),
            Shows::All => "For the whole work".into(),
        };
        let here = cx.listener(|this, _: &ClickEvent, window, cx| this.address_here(window, cx));
        let button = Button::new("send-here", "Send here").small().quiet().on_click(here);
        Some(Banner::new("message-for", text.clone()).name(text).bare().child(button))
    }

    pub(super) fn own_work<'a>(&self, cx: &'a App) -> Option<&'a Work> {
        cx.replica().work_of(&self.id)
    }

    fn part_step<'a>(&self, cx: &'a App) -> Option<&'a WorkStep> {
        match &self.part.as_ref()?.shows {
            Shows::Step(key) => self.own_work(cx)?.step(key),
            Shows::All | Shows::Ticket => None,
        }
    }

    pub(super) fn task(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let text = self.part.as_ref().map(|part| part.task.clone()).unwrap_or_default();
        let short = text.split("\n\n").next().unwrap_or_default().to_string();
        let more = short.len() < text.len();
        let opened = self.opened.contains(&TASK);
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(TASK, index, cx));
        TaskCard::new("step-task", "Task of this step", if opened { text } else { short.into() })
            .when(more, |card| card.opens(opened, toggle))
            .into_any_element()
    }

    pub(super) fn step_start(&self, turn: u32, cx: &App) -> AnyElement {
        let work = self.own_work(cx);
        let step = work.and_then(|work| work.step_of(&self.turn(turn, cx)?.id));
        let (sign, name) = step.map(|step| (step.model.sign, step.model.name.clone())).unwrap_or_default();
        parting(crew::sign(sign), name, cx).into_any_element()
    }

    pub(super) fn note(&self, at: usize, cx: &App) -> AnyElement {
        let note = self.part_step(cx).and_then(|step| step.notes.get(at)).cloned().unwrap_or_default();
        let chips = note.attachments.iter().enumerate();
        let chips = chips
            .map(|(index, one)| super::composer::chip(("noted", at * 100 + index), one, None, cx).into_any_element());
        said(("step-note", at), note.text.clone(), chips.collect(), cx).into_any_element()
    }

    pub(super) fn quiet(&self, cx: &App) -> AnyElement {
        let step = self.part_step(cx);
        let workspace = self.own_work(cx).map(|work| &work.workspace);
        let agent = step.map(|step| crew::doer(&step.model, workspace, cx).name).unwrap_or_default();
        let text: SharedString = match step {
            Some(step) if step.runs == 0 && step.notes.is_empty() => {
                format!("Nothing was said about this step. What you write here waits for {agent}.").into()
            }
            Some(step) if step.runs == 0 => format!("{agent} reads it when the step starts.").into(),
            _ => "Nothing was said about this step. Ask here.".into(),
        };
        faint_line(text.clone(), cx).type_row().id("step-quiet").test_support().aria_label(text).into_any_element()
    }
}
