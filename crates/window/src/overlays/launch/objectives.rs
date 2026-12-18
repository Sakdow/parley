//! The list of the objectives: what is checked, and what the user changes in it.

use super::{Launch, Load};
use crate::{client::Ask as _, reviews::is_hidden, words};
use gpui_kit::component::input::{InputState, TextareaState};
use protocol::{Command, ObjectiveDraft, ObjectiveTemplate, Query, Reply};
use ui::prelude::*;

/// The words of an objective while the user changes them.
pub struct Editing {
    pub key: String,
    pub title: Entity<InputState>,
    pub detail: Entity<TextareaState>,
    /// The objective of the app has other words than the original ones.
    pub can_restore: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Title,
    Detail,
}

impl Editing {
    fn new(objective: &ObjectiveTemplate, window: &mut Window, cx: &mut Context<Launch>) -> Self {
        let ObjectiveTemplate { key, title, detail, builtin, changed, .. } = objective.clone();
        let title =
            cx.new(|cx| InputState::new(window, cx).placeholder("Une phrase vraie ou fausse").default_value(title));
        let detail = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 7)
                .placeholder("Où chercher, ce qui compte (facultatif)")
                .default_value(detail)
        });
        title.focus_handle(cx).focus(window, cx);
        Self { key, title, detail, can_restore: builtin && changed }
    }

    /// The field that has the keyboard.
    pub fn focused(&self, window: &Window, cx: &App) -> Option<Part> {
        if self.title.focus_handle(cx).is_focused(window) {
            Some(Part::Title)
        } else {
            self.detail.focus_handle(cx).is_focused(window).then_some(Part::Detail)
        }
    }
}

impl Launch {
    pub(super) fn ask_options(&self, cx: &mut Context<Self>) {
        let slug = cx.replica().pulls.get(&self.pull).map(|pull| pull.slug.clone()).unwrap_or_default();
        let templates = cx.ask(Query::Templates { slug });
        cx.spawn(async move |this, cx| {
            let answer = templates.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Templates(templates)) => this.take(templates, cx),
                    Ok(_) => {}
                    Err(refusal) => {
                        let (advice, detail) = words::refusal(&refusal);
                        this.load = Load::Failed(words::join([advice.into(), detail]));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The first time, the first objective that this pull request did not have is checked. Then a new objective comes
    /// first and checked, and the others keep their place.
    fn take(&mut self, mut templates: Vec<ObjectiveTemplate>, cx: &App) {
        if self.load == Load::Ready {
            let place = |key: &str| self.options.iter().position(|option| option.key == key);
            let new = templates.iter().filter(|template| place(&template.key).is_none());
            self.checked.extend(new.map(|template| template.key.clone()));
            templates.sort_by_key(|template| place(&template.key).map_or(0, |place| place + 1));
        } else {
            let settings = &cx.replica().settings.review;
            let mut shown = templates.iter().filter(|template| !is_hidden(template, settings));
            let first = shown.find(|template| !self.was_launched(&template.title, cx));
            self.checked.extend(first.map(|template| template.key.clone()));
        }
        self.checked.retain(|key| templates.iter().any(|template| template.key == *key));
        self.options = templates;
        self.load = Load::Ready;
    }

    pub(super) fn was_launched(&self, title: &str, cx: &App) -> bool {
        cx.replica().objectives_of(&self.pull).iter().any(|objective| objective.title == title)
    }

    /// The objectives in the list, or the ones that the user hid.
    pub(super) fn listed(&self, hidden: bool, cx: &App) -> Vec<ObjectiveTemplate> {
        let settings = &cx.replica().settings.review;
        self.options.iter().filter(|option| is_hidden(option, settings) == hidden).cloned().collect()
    }

    /// The place of the cursor. The list can be shorter than at the last key.
    pub(super) fn place(&self, cx: &App) -> usize {
        self.cursor.min(self.listed(false, cx).len().saturating_sub(1))
    }

    fn at(&self, index: usize, cx: &App) -> Option<ObjectiveTemplate> {
        self.listed(false, cx).into_iter().nth(index)
    }

    /// The objective that the user writes.
    pub(super) fn own(&self, cx: &App) -> Option<ObjectiveDraft> {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let own = ObjectiveDraft { title: text(&self.title), detail: text(&self.detail) };
        Some(own).filter(|own| !own.title.is_empty())
    }

    pub(super) fn objectives(&self, cx: &App) -> Vec<ObjectiveDraft> {
        let checked = self.listed(false, cx).into_iter().filter(|option| self.checked.contains(&option.key));
        let checked = checked.map(|one| ObjectiveDraft { title: one.title, detail: one.detail });
        self.own(cx).into_iter().chain(checked).collect()
    }

    pub(super) fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(option) = self.at(index, cx) else { return };
        if !self.checked.remove(&option.key) {
            self.checked.insert(option.key);
        }
        self.cursor = index;
        cx.notify();
    }

    /// Keeps the sentence for the next reviews.
    pub(super) fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ObjectiveDraft { title, detail }) = self.own(cx) else { return };
        let answer = cx.command_result(Command::SaveObjective { key: None, title, detail });
        cx.spawn_in(window, async move |this, cx| {
            if answer.await.is_err() {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                for input in [&this.title, &this.detail] {
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                }
                this.title.focus_handle(cx).focus(window, cx);
                this.scroll.scroll_to_item(0);
                this.ask_options(cx);
            });
        })
        .detach();
    }

    /// An objective of the user goes. One of the app takes its original words.
    pub(super) fn forget(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        self.removing = None;
        self.change(Command::ForgetObjective { key }, window, cx);
    }

    /// The form stays open if the engine refuses, so the user loses no word.
    fn change(&self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.command_result(command);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await.is_ok() {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.stop_editing(window, cx);
                    this.ask_options(cx);
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn edit(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(option) = self.at(index, cx) else { return };
        self.removing = None;
        self.cursor = index;
        self.editing = Some(Editing::new(&option, window, cx));
        self.scroll.scroll_to_item(index);
        cx.notify();
    }

    pub(super) fn stop_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            self.list.focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = &self.editing else { return };
        let title = editing.title.read(cx).value().trim().to_string();
        let detail = editing.detail.read(cx).value().trim().to_string();
        let key = editing.key.clone();
        let is_same =
            |option: &ObjectiveTemplate| option.key == key && option.title == title && option.detail == detail;
        if self.options.iter().any(is_same) {
            self.stop_editing(window, cx);
        } else if !title.is_empty() {
            self.change(Command::SaveObjective { key: Some(key), title, detail }, window, cx);
        }
    }

    pub(super) fn hide(&mut self, key: &str, hidden: bool, cx: &mut Context<Self>) {
        self.set_style(
            |review| {
                review.hidden.retain(|other| other != key);
                if hidden {
                    review.hidden.push(key.to_string());
                }
            },
            cx,
        );
    }

    /// One of the user asks first, because nothing gives it back. One of the app only hides.
    pub(super) fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        match self.at(index, cx) {
            Some(option) if option.builtin => self.hide(&option.key, true, cx),
            Some(option) => self.removing = Some(option.key),
            None => {}
        }
        cx.notify();
    }
}
