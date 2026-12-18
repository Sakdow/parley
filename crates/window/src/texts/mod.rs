//! The texts that the app writes to Claude and to Git. The user reads and changes each one, for all the repositories or
//! for one.
//!
//! A text that the user did not save yet stays in `drafts`, so a look at another text loses nothing.

pub mod check;
mod compare;
pub mod draw;
pub mod editor;
pub mod say;

use crate::{
    client::{Ask as _, News},
    go::Close,
    panel::diff::{DiffEvent, DiffView},
    words,
};
use check::{GENERAL, expand};
use compare::compare;
use editor::{Changed, TextEditor};
use protocol::{Command, Live, PromptGroup, PromptInfo, Query, Reply, Repo, replica::Touch};
use std::{collections::BTreeMap, time::Duration};
use ui::prelude::*;

/// A shorter wait shows nothing, so the page does not blink.
const PATIENCE: Duration = Duration::from_millis(300);
/// In a narrower window, the values go below the text.
const ROOM: f32 = 1_120.;

#[derive(Debug, Clone, PartialEq)]
enum Load {
    Started,
    Slow,
    Failed(String),
    Ready,
}

/// The key of a text and the repository, if the text is only for this one.
type Place = (String, Option<String>);

struct Draft {
    text: String,
    /// The saved text when the user started. Claude and the user can change the file outside the app.
    base: String,
}

pub struct Texts {
    load: Load,
    prompts: Vec<PromptInfo>,
    place: Place,
    /// The repository that the user chose. It stays while he reads a text that is the same in all of them.
    scope: Option<String>,
    drafts: BTreeMap<Place, Draft>,
    editor: Entity<TextEditor>,
    diff: Entity<DiffView>,
    comparing: bool,
    /// The text is not the original one.
    differs: bool,
    /// The menu of the repositories is open.
    choosing: bool,
    saving: bool,
    list: FocusHandle,
    scroll: ScrollHandle,
    _events: [Subscription; 3],
}

/// The text of all the repositories.
pub fn general(prompt: &PromptInfo) -> &str {
    prompt.general.as_deref().unwrap_or(&prompt.original)
}

/// What the app sends if the user changes nothing: the original text, or the one of all the repositories.
fn original(prompt: &PromptInfo, repo: Option<&str>) -> String {
    repo.map_or_else(|| prompt.original.clone(), |_| format!("{{{{{GENERAL}}}}}\n"))
}

fn own<'a>(prompt: &'a PromptInfo, repo: Option<&str>) -> Option<&'a String> {
    match repo {
        Some(repo) => prompt.repos.get(repo),
        None => prompt.general.as_ref(),
    }
}

fn saved(prompt: &PromptInfo, repo: Option<&str>) -> String {
    own(prompt, repo).cloned().unwrap_or_else(|| original(prompt, repo))
}

/// The app corrects itself outside the repositories of the user.
fn has_scope(prompt: &PromptInfo) -> bool {
    prompt.group != PromptGroup::Maintainer
}

fn is_same(a: &str, b: &str) -> bool {
    a.trim() == b.trim()
}

impl Texts {
    pub fn new(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let editor = TextEditor::new(ROOM, window, cx);
            let diff = DiffView::new(|_, _, _| div().into_any_element(), cx);
            let events = [
                cx.subscribe(&editor, |this: &mut Self, _, _: &Changed, cx| this.typed(cx)),
                cx.subscribe(&diff, |this: &mut Self, diff, event: &DiffEvent, cx| {
                    if let DiffEvent::Unfold { path, block } = event {
                        let (_, text) = this.sides(cx);
                        diff.update(cx, |diff, cx| diff.unfold(path, *block, &text, cx));
                    }
                }),
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => this.ask(window, cx),
                    News::Live(live) if matches!(**live, Live::PromptsChanged) => this.ask(window, cx),
                    News::Touch(Touch::Shell) => cx.notify(),
                    _ => {}
                }),
            ];
            let mut this = Self {
                load: Load::Started,
                prompts: Vec::new(),
                place: Place::default(),
                scope: None,
                drafts: BTreeMap::new(),
                editor,
                diff,
                comparing: false,
                differs: false,
                choosing: false,
                saving: false,
                list: cx.focus_handle(),
                scroll: ScrollHandle::new(),
                _events: events,
            };
            this.start(window, cx);
            this
        })
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load = Load::Started;
        self.ask(window, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                if this.load == Load::Started {
                    this.load = Load::Slow;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn ask(&self, window: &mut Window, cx: &mut Context<Self>) {
        let prompts = cx.ask(Query::Prompts);
        cx.spawn_in(window, async move |this, cx| {
            let answer = prompts.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match answer {
                    Ok(Reply::Prompts(prompts)) => this.take(prompts, window, cx),
                    Ok(_) => {}
                    // The texts that are on the screen are still good.
                    Err(_) if this.load == Load::Ready => {}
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

    fn take(&mut self, prompts: Vec<PromptInfo>, window: &mut Window, cx: &mut Context<Self>) {
        self.prompts = prompts;
        self.load = Load::Ready;
        let prompts = &self.prompts;
        let find = |key: &str| prompts.iter().find(|prompt| prompt.key == key);
        self.drafts
            .retain(|(key, repo), draft| find(key).is_some_and(|prompt| saved(prompt, repo.as_deref()) != draft.text));
        if find(&self.place.0).is_none() {
            self.place = (self.prompts.first().map(|prompt| prompt.key.clone()).unwrap_or_default(), None);
        }
        let stays = self.wanted().is_some_and(|text| text == self.editor.read(cx).text(cx));
        if !stays {
            self.open(window, cx);
        }
    }

    fn prompt(&self) -> Option<&PromptInfo> {
        self.prompts.iter().find(|prompt| prompt.key == self.place.0)
    }

    fn repo(&self) -> Option<&str> {
        self.place.1.as_deref()
    }

    /// The text to edit: what the user wrote, or what is saved.
    fn wanted(&self) -> Option<String> {
        let draft = self.drafts.get(&self.place).map(|draft| draft.text.clone());
        draft.or_else(|| Some(saved(self.prompt()?, self.repo())))
    }

    /// Shows the text of `place`.
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(text), Some(prompt)) = (self.wanted(), self.prompt()) else { return };
        let (values, above) = (prompt.values.clone(), self.repo().map(|_| general(prompt).to_string()));
        self.editor.update(cx, |editor, cx| editor.open(&text, &values, above, window, cx));
        self.look(&text, cx);
    }

    fn choose(&mut self, repo: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.scope = repo;
        self.show(self.place.0.clone(), window, cx);
    }

    fn show(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        self.choosing = false;
        let prompt = self.prompts.iter().find(|prompt| prompt.key == key);
        let repo = self.scope.clone().filter(|_| prompt.is_some_and(has_scope));
        let place = (key, repo);
        if self.place != place {
            self.place = place;
            self.open(window, cx);
        }
        cx.notify();
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text(cx);
        let Some(saved) = self.prompt().map(|prompt| saved(prompt, self.repo())) else { return };
        if text == saved {
            self.drafts.remove(&self.place);
        } else {
            let draft = self.drafts.entry(self.place.clone());
            draft.or_insert_with(|| Draft { text: String::new(), base: saved }).text.clone_from(&text);
        }
        self.look(&text, cx);
    }

    /// Compares the text with the original one.
    fn look(&mut self, text: &str, cx: &mut Context<Self>) {
        self.differs = self.prompt().is_some_and(|prompt| !is_same(text, &original(prompt, self.repo())));
        self.comparing &= self.differs;
        if self.comparing {
            self.compare(cx);
        }
        cx.notify();
    }

    /// What the app sends without the user, and with the text on the screen.
    fn sides(&self, cx: &App) -> (String, String) {
        let text = self.editor.read(cx).text(cx);
        match (self.prompt(), self.repo()) {
            (Some(prompt), Some(_)) => (general(prompt).to_string(), expand(&text, general(prompt))),
            (Some(prompt), None) => (prompt.original.clone(), text),
            (None, _) => (String::new(), text),
        }
    }

    fn compare(&mut self, cx: &mut Context<Self>) {
        self.comparing = true;
        let (old, new) = self.sides(cx);
        let file = compare(&format!("{}.md", self.place.0), &old, &new);
        self.diff.update(cx, |diff, cx| diff.set_files(vec![file], cx));
        cx.notify();
    }

    fn is_changed(&self) -> bool {
        self.drafts.contains_key(&self.place)
    }

    /// The file changed after the user started to write.
    fn has_moved(&self) -> bool {
        let saved = self.prompt().map(|prompt| saved(prompt, self.repo()));
        self.drafts.get(&self.place).is_some_and(|draft| Some(&draft.base) != saved.as_ref())
    }

    fn can_save(&self, cx: &App) -> bool {
        self.is_changed() && !self.saving && self.editor.read(cx).verdict().problem.is_none()
    }

    /// A text like the original one is not kept, so it follows the next versions of the app.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompt().filter(|_| self.can_save(cx)) else { return };
        let (place, text) = (self.place.clone(), self.editor.read(cx).text(cx));
        let (key, repo) = place.clone();
        let kept = Some(text.clone()).filter(|text| !is_same(text, &original(prompt, self.repo())));
        let command = match kept.clone() {
            Some(text) => Command::SavePrompt { key, repo, text },
            None => Command::ResetPrompt { key, repo },
        };
        self.saving = true;
        let answer = cx.command_result(command);
        cx.spawn_in(window, async move |this, cx| {
            let is_saved = answer.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                if is_saved {
                    this.keep(place, text, kept, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The text is in its file. What the user wrote after the click stays a draft.
    fn keep(&mut self, place: Place, sent: String, kept: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(prompt) = self.prompts.iter_mut().find(|prompt| prompt.key == place.0) else { return };
        match (&place.1, kept) {
            (None, kept) => prompt.general = kept,
            (Some(repo), Some(text)) => drop(prompt.repos.insert(repo.clone(), text)),
            (Some(repo), None) => drop(prompt.repos.remove(repo)),
        }
        let saved = saved(prompt, place.1.as_deref());
        match self.drafts.get_mut(&place) {
            Some(draft) if draft.text != sent => draft.base.clone_from(&saved),
            _ => drop(self.drafts.remove(&place)),
        }
        if self.place == place && !self.is_changed() && self.editor.read(cx).text(cx) != saved {
            self.open(window, cx);
        }
    }

    /// Gives the saved text back.
    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drafts.remove(&self.place);
        self.open(window, cx);
    }

    /// Puts the original text in the editor. Only « Enregistrer » keeps it, so a wrong click loses nothing.
    fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.prompt().map(|prompt| original(prompt, self.repo())) else { return };
        self.editor.update(cx, |editor, cx| editor.replace(&text, window, cx));
    }

    /// The folder of the texts of each repository and its name. A repository without a forge has only its name.
    fn repos(&self, cx: &App) -> Vec<(String, String)> {
        let folder = |repo: &Repo| repo.slug.clone().unwrap_or_else(|| repo.name.clone());
        let mut repos: Vec<_> = cx.replica().repos.values().map(|repo| (folder(repo), repo.name.clone())).collect();
        for slug in self.prompts.iter().flat_map(|prompt| prompt.repos.keys()) {
            if repos.iter().all(|(known, _)| known != slug) {
                repos.push((slug.clone(), slug.clone()));
            }
        }
        repos.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        repos.dedup_by(|a, b| a.0 == b.0);
        repos
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.prompts.iter().position(|prompt| prompt.key == self.place.0).unwrap_or(0);
        let at = at.saturating_add_signed(by).min(self.prompts.len().saturating_sub(1));
        let Some(key) = self.prompts.get(at).map(|prompt| prompt.key.clone()) else { return };
        self.show(key, window, cx);
        self.scroll.scroll_to_item(self.child_of(at));
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "s" if modifiers.secondary(cx) => self.save(window, cx),
            _ if modifiers.modified() || !self.list.is_focused(window) => return,
            "up" => self.step(-1, window, cx),
            "down" => self.step(1, window, cx),
            "home" => self.step(isize::MIN, window, cx),
            "end" => self.step(isize::MAX, window, cx),
            "enter" | "right" => self.editor.focus_handle(cx).focus(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Escape closes the menu, then leaves the editor, where Tab writes a tab.
    fn close(&mut self, _: &Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing {
            self.choosing = false;
            cx.notify();
        } else if self.editor.focus_handle(cx).is_focused(window) {
            self.list.focus(window, cx);
        } else {
            cx.propagate();
        }
    }
}

impl Focusable for Texts {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_without_a_text_follows_the_general_one() {
        let mut prompt = PromptInfo {
            key: "review".into(),
            group: PromptGroup::Review,
            title: String::new(),
            about: String::new(),
            values: Vec::new(),
            original: "The original".into(),
            general: None,
            repos: BTreeMap::new(),
            file: "review.md".into(),
        };
        assert_eq!(saved(&prompt, None), "The original");
        assert_eq!(saved(&prompt, Some("team/app")), "{{general}}\n");
        prompt.general = Some("Mine".into());
        assert_eq!((saved(&prompt, None).as_str(), general(&prompt)), ("Mine", "Mine"));
        assert_eq!(original(&prompt, None), "The original");
        prompt.repos.insert("team/app".into(), "For the app".into());
        assert_eq!(saved(&prompt, Some("team/app")), "For the app");
        assert!(own(&prompt, Some("team/other")).is_none());
    }
}
