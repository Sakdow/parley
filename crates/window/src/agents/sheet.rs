//! What the pages of a profile, of a step and of a list share: each one changes an object of the settings.

use super::Shown;
use crate::{
    client::Ask as _,
    go::{Go, Target, Then},
};
use gpui_kit::component::input::InputState;
use protocol::{Command, CrewSettings, Profile, Query, Reply, StepList, StepModel};
use std::time::Duration;
use ui::prelude::*;

/// The user still writes during this time.
pub const TYPING: Duration = Duration::from_millis(400);

/// What a page asks of the page of the agents.
pub enum Open {
    Show(Shown),
    /// The object has another id, and its page stays.
    Renamed(Shown),
    /// The settings lost the object.
    Gone,
    NewProfile(Box<Profile>),
    NewStep(Box<StepModel>),
    NewList(StepList),
}

/// Changes the profiles, the steps or the lists of the settings.
pub fn change(cx: &mut App, change: impl FnOnce(&mut CrewSettings)) {
    let mut settings = cx.settings().clone();
    change(&mut settings.crew);
    if settings != *cx.settings() {
        cx.command(Command::UpdateSettings(settings.into()));
    }
}

/// Puts back the profiles, the steps and the lists as they are now. The page then shows `target`.
pub fn undo(target: Option<Shown>, cx: &App) -> Then {
    let old = cx.settings().crew.clone();
    let target = target.and_then(|shown| match shown {
        Shown::Agent(_) => None,
        Shown::Profile(id) => Some(Target::Profile(id)),
        Shown::Step(id) => Some(Target::StepModel(id)),
        Shown::List(id) => Some(Target::StepList(id)),
    });
    Then::run(move |window, cx| {
        change(cx, |crew| crew.clone_from(&old));
        if let Some(target) = target.clone() {
            window.dispatch_action(Box::new(Go(target)), cx);
        }
    })
}

/// A field of one line, with its first text.
pub fn line(hint: &'static str, text: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(text.to_string()))
}

/// Writes a text in a field, when it does not have it already.
pub fn set_line(field: &Entity<InputState>, text: &str, window: &mut Window, cx: &mut App) {
    if field.read(cx).value().trim() != text {
        field.update(cx, |field, cx| field.set_value(text.to_string(), window, cx));
    }
}

/// A prompt that is the one of the app is not a text of the user, so it follows the app.
pub fn own_text(written: &str, app: &str) -> String {
    let text = written.trim();
    if text == app { String::new() } else { text.to_string() }
}

/// The text that a profile or a step of the app has in the prompts.
pub fn app_text(is_of_the_app: bool, key: String, cx: &mut App) -> Task<String> {
    if !is_of_the_app {
        return Task::ready(String::new());
    }
    let asked = cx.ask(Query::Prompts);
    cx.spawn(async move |_| {
        let Ok(Reply::Prompts(prompts)) = asked.await else { return String::new() };
        let found = prompts.into_iter().find(|prompt| prompt.key == key);
        found.map(|prompt| prompt.general.unwrap_or(prompt.original).trim().to_string()).unwrap_or_default()
    })
}

/// The text of the app that a step needs when it gets its own id. Empty for a step that has its own text.
pub fn step_text(step: &StepModel, cx: &mut App) -> Task<String> {
    let is_bare = step.prompt.trim().is_empty() && StepModel::is_of_the_app(&step.id);
    app_text(is_bare, format!("step_{}", step.id), cx)
}

/// An object of the settings on its page. The page shows a change at once, and takes the changes from elsewhere.
pub struct Kept<T> {
    pub now: T,
    /// The last one that the settings had, or that the page sent.
    saved: T,
    /// The settings did not confirm the last change yet.
    waits: bool,
}

impl<T: Clone + PartialEq> Kept<T> {
    /// `waits` is for a new object, which the settings do not have yet.
    pub fn new(object: T, waits: bool) -> Self {
        Self { now: object.clone(), saved: object, waits }
    }

    pub fn waits(&self) -> bool {
        self.waits
    }

    /// The change to send, if there is one.
    pub fn take(&mut self) -> Option<T> {
        (self.now != self.saved).then(|| {
            self.saved = self.now.clone();
            self.waits = true;
            self.now.clone()
        })
    }

    /// Changes what shows and what the settings have.
    pub fn both(&mut self, change: impl Fn(&mut T)) {
        change(&mut self.now);
        change(&mut self.saved);
    }

    /// The object is gone, so nothing of it goes to the settings.
    pub fn forget(&mut self) {
        self.saved = self.now.clone();
        self.waits = true;
    }

    /// The settings changed. It is true when the page has to show another object.
    pub fn hear(&mut self, object: T) -> bool {
        if object == self.saved {
            self.waits = false;
            return false;
        }
        if self.waits || self.now != self.saved {
            return false;
        }
        (self.now, self.saved) = (object.clone(), object);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Kept;

    #[test]
    fn a_page_keeps_what_the_user_writes_and_takes_the_other_changes() {
        let mut kept = Kept::new(1, false);
        kept.now = 2;
        assert!(!kept.hear(1), "the settings did not change");
        assert_eq!(kept.take(), Some(2));
        assert!(!kept.hear(1), "the change is on its way");
        assert!(!kept.hear(2));
        assert_eq!((kept.take(), kept.now), (None, 2));
        assert!(kept.hear(1), "an undo comes from elsewhere");
        assert_eq!(kept.now, 1);
    }

    #[test]
    fn a_text_of_the_app_is_not_a_text_of_the_user() {
        assert_eq!(super::own_text(" Write the code \n", "Write the code"), "");
        assert_eq!(super::own_text("Write", "Write the code"), "Write");
    }
}
