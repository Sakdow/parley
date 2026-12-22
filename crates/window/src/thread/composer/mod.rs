//! The message to write: the text, what goes with it, the mode and the model.

mod draft;
mod paste;
mod recall;

use crate::{client::Ask as _, go::AddSelection, models, words};
use gpui_kit::component::input::{InputEvent, TextareaState};
pub use paste::Pastes;
use protocol::{
    Activity, Attachment, Command, Effort, Equipment, FoundFile, Mode, Query, Reply, SendWhen, ThreadId, ThreadStatus,
    WorkspaceId,
};
pub use recall::RecallMessage;
use std::path::PathBuf;
use ui::prelude::*;

const ROWS: (usize, usize) = (1, 12);
const SUGGESTIONS: usize = 8;

pub enum ComposerEvent {
    Send {
        text: String,
        attachments: Vec<Attachment>,
        when: SendWhen,
    },
    /// A number key on an empty message while a question waits: the choice at this index.
    Pick(u32),
    /// Escape on an empty message: the user goes back to the choices of the question.
    Choices,
    /// Enter on an empty message while a permission or a plan waits.
    Accept,
    Stop,
}

/// What the thread waits for. It changes the help text and the meaning of Enter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Waiting {
    #[default]
    Nothing,
    Permission,
    /// The plan of Claude waits. A text goes back to Claude as what to change in it.
    Plan,
    Question,
    /// The user answers a question in their own words, so a number key writes a number.
    OwnAnswer,
}

#[derive(Clone, Copy, PartialEq)]
enum MenuOpen {
    Mode,
    Model,
}

/// A list that helps to complete the word at the cursor.
struct Suggest {
    /// The bytes of the word in the text, with its first sign.
    word: std::ops::Range<usize>,
    items: Vec<Suggestion>,
    selected: usize,
}

/// The name that the message box gives to `key_context`.
const CONTEXT: &str = "Composer";
/// Where the keys of the box apply. In its text field, they come before the keys of the field, such as `up`.
pub const TEXT: &str = "Composer > Input";

#[derive(Clone)]
struct Suggestion {
    label: String,
    detail: String,
    /// `None` for a skill.
    icon: Option<FileIcon>,
    attachment: Attachment,
}

pub struct Composer {
    /// `None` on the page of a new thread.
    thread: Option<ThreadId>,
    workspace: Option<WorkspaceId>,
    input: Entity<TextareaState>,
    pub attachments: Vec<Attachment>,
    /// The choices of a thread that does not exist yet.
    pub mode: Mode,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    waiting: Waiting,
    menu: Option<MenuOpen>,
    suggest: Option<Suggest>,
    equipment: Option<Equipment>,
    /// Gives the text to the engine after a pause of the user.
    keeping: Option<Task<()>>,
    /// The text came back from the thread, written at this time.
    restored: Option<protocol::Timestamp>,
    _input: Subscription,
}

impl EventEmitter<ComposerEvent> for Composer {}

impl Composer {
    pub fn new(thread: Option<ThreadId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let input = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(ROWS.0, ROWS.1)
                    .submit_on_enter(true)
                    .placeholder(placeholder(thread.is_some(), Waiting::Nothing))
            });
            let settings = &cx.replica().settings.claude;
            let workspace = thread.as_ref().and_then(|id| cx.replica().threads.get(id)).map(|t| t.workspace.clone());
            let mut this = Self {
                mode: settings.mode,
                model: settings.model.clone(),
                effort: settings.effort,
                workspace,
                _input: cx.subscribe_in(&input, window, Self::typed),
                input,
                thread,
                attachments: Vec::new(),
                waiting: Waiting::Nothing,
                menu: None,
                suggest: None,
                equipment: None,
                keeping: None,
                restored: None,
            };
            this.restore_draft(window, cx);
            this
        })
    }

    pub fn set_workspace(&mut self, workspace: WorkspaceId) {
        self.workspace = Some(workspace);
    }

    pub fn set_waiting(&mut self, waiting: Waiting, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.waiting, waiting) != waiting {
            let text = placeholder(self.thread.is_some(), waiting);
            self.input.update(cx, |input, cx| input.set_placeholder(text, window, cx));
        }
    }

    pub fn is_empty(&self, cx: &App) -> bool {
        self.input.read(cx).value().trim().is_empty()
    }

    /// Adds a block after what the message box has, and puts the cursor after it.
    pub fn quote(&mut self, block: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            let typed = input.value().trim_end().to_string();
            let text = if typed.is_empty() { block.to_string() } else { format!("{typed}\n\n{block}") };
            input.set_value(text.clone(), window, cx);
            input.set_selections(vec![(text.len()..text.len(), false)], cx);
            input.focus(window, cx);
        });
        self.keep_draft(cx);
    }

    pub fn attach(&mut self, attachment: Attachment, cx: &mut Context<Self>) {
        if !self.attachments.contains(&attachment) {
            self.attachments.push(attachment);
        }
        cx.notify();
    }

    fn is_working(&self, cx: &App) -> bool {
        let thread = self.thread.as_ref().and_then(|id| cx.replica().threads.get(id));
        thread.is_some_and(|thread| thread.status == ThreadStatus::Working || thread.activity == Activity::Asking)
    }

    fn typed(&mut self, _: &Entity<TextareaState>, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { shift: true, .. } => {}
            InputEvent::PressEnter { .. } if self.suggest.is_some() => self.accept_suggestion(window, cx),
            InputEvent::PressEnter { .. } => {
                let when = if window.modifiers().alt { SendWhen::AfterTurn } else { SendWhen::Now };
                self.submit(when, window, cx);
            }
            InputEvent::Change => {
                self.look_for_suggestions(cx);
                self.keep_draft(cx);
            }
            InputEvent::Blur => {
                self.suggest = None;
                cx.notify();
            }
            InputEvent::Focus => cx.notify(),
        }
    }

    pub(super) fn submit(&mut self, when: SendWhen, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_string();
        if text.is_empty() && self.attachments.is_empty() {
            if matches!(self.waiting, Waiting::Permission | Waiting::Plan) {
                cx.emit(ComposerEvent::Accept);
            }
            return;
        }
        let attachments = std::mem::take(&mut self.attachments);
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.suggest = None;
        // The engine takes the draft with the message.
        (self.keeping, self.restored) = (None, None);
        cx.emit(ComposerEvent::Send { text, attachments, when });
        cx.notify();
    }

    fn look_for_suggestions(&mut self, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        let (text, cursor) = (input.value(), input.cursor());
        let Some((sign, word)) = word_at(&text, cursor) else {
            if self.suggest.take().is_some() {
                cx.notify();
            }
            return;
        };
        let query = text[word.start + 1..word.end].to_string();
        match sign {
            '/' => self.suggest_skills(word, &query, cx),
            _ => self.suggest_files(word, query, cx),
        }
    }

    fn suggest_skills(&mut self, word: std::ops::Range<usize>, query: &str, cx: &mut Context<Self>) {
        let Some(equipment) = &self.equipment else {
            let Some(thread) = self.thread.clone().or_else(|| cx.replica().threads.keys().next().cloned()) else {
                return;
            };
            let equipment = cx.ask(Query::Equipment { thread });
            cx.spawn(async move |this, cx| {
                if let Ok(Reply::Equipment(equipment)) = equipment.await {
                    let _ = this.update(cx, |this, cx| {
                        this.equipment = Some(*equipment);
                        this.look_for_suggestions(cx);
                    });
                }
            })
            .detach();
            return;
        };
        let query = query.to_lowercase();
        let mut skills: Vec<_> = equipment.skills.iter().filter(|s| s.name.to_lowercase().contains(&query)).collect();
        skills.sort_by_key(|skill| (!skill.name.starts_with(&query), std::cmp::Reverse(skill.used)));
        let items = skills
            .into_iter()
            .take(SUGGESTIONS)
            .map(|skill| Suggestion {
                label: skill.name.clone(),
                detail: skill.text.clone(),
                icon: None,
                attachment: Attachment::Skill { name: skill.name.clone() },
            })
            .collect();
        self.show_suggestions(word, items, cx);
    }

    fn suggest_files(&mut self, word: std::ops::Range<usize>, text: String, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone() else { return };
        let files = cx.ask(Query::FindFile { workspace, text });
        cx.spawn(async move |this, cx| {
            let Ok(Reply::Files(files)) = files.await else { return };
            let _ = this.update(cx, |this, cx| {
                let input = this.input.read(cx);
                let current = word_at(&input.value(), input.cursor());
                if current.is_none_or(|(_, now)| now != word) {
                    return;
                }
                let repos = &cx.replica().repos;
                let item = |FoundFile { repo, path, .. }: FoundFile| Suggestion {
                    icon: Some(FileIcon::of(&path)),
                    label: words::file_name(&path).into(),
                    detail: format!("{} {path}", repos.get(&repo).map_or("", |repo| repo.name.as_str())),
                    attachment: Attachment::File { repo, path },
                };
                let items = files.into_iter().take(SUGGESTIONS).map(item).collect();
                this.show_suggestions(word, items, cx);
            });
        })
        .detach();
    }

    fn show_suggestions(&mut self, word: std::ops::Range<usize>, items: Vec<Suggestion>, cx: &mut Context<Self>) {
        self.suggest = (!items.is_empty()).then_some(Suggest { word, items, selected: 0 });
        cx.notify();
    }

    fn accept_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(suggest) = self.suggest.take() else { return };
        let Some(item) = suggest.items.get(suggest.selected).cloned() else { return };
        self.input.update(cx, |input, cx| {
            let text = input.value();
            let rest = text[suggest.word.end..].trim_start();
            let text = format!("{}{rest}", &text[..suggest.word.start]);
            input.set_value(text, window, cx);
        });
        self.attach(item.attachment, cx);
    }

    fn move_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(suggest) = &mut self.suggest else { return cx.propagate() };
        suggest.selected = (suggest.selected as isize + step).rem_euclid(suggest.items.len() as isize) as usize;
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "up" | "down" if self.suggest.is_some() => {
                self.move_selection(if key == "up" { -1 } else { 1 }, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            "tab" if self.suggest.is_some() => {
                self.accept_suggestion(window, cx);
                window.prevent_default();
                cx.stop_propagation();
            }
            "escape" if self.suggest.is_some() || self.menu.is_some() => {
                self.suggest = None;
                self.menu = None;
                cx.notify();
                cx.stop_propagation();
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9"
                if self.waiting == Waiting::Question && self.input.read(cx).value().is_empty() =>
            {
                let index = key.parse::<u32>().unwrap_or(1) - 1;
                cx.emit(ComposerEvent::Pick(index));
                window.prevent_default();
                cx.stop_propagation();
            }
            "escape" if self.waiting == Waiting::OwnAnswer && self.input.read(cx).value().is_empty() => {
                cx.emit(ComposerEvent::Choices);
                cx.stop_propagation();
            }
            "backspace" if self.input.read(cx).value().is_empty() && self.attachments.pop().is_some() => cx.notify(),
            _ => {}
        }
    }

    fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.mode = mode;
        self.menu = None;
        if let Some(thread) = self.thread.clone() {
            cx.command(Command::SetMode { thread, mode });
        }
        cx.notify();
    }

    fn set_model(&mut self, model: Option<String>, cx: &mut Context<Self>) {
        self.model.clone_from(&model);
        self.menu = None;
        if let Some(thread) = self.thread.clone() {
            cx.command(Command::SetModel { thread, model });
        }
        cx.notify();
    }

    fn set_effort(&mut self, effort: Option<Effort>, cx: &mut Context<Self>) {
        self.effort = effort;
        self.menu = None;
        if let Some(thread) = self.thread.clone() {
            cx.command(Command::SetEffort { thread, effort });
        }
        cx.notify();
    }

    fn pick_files(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let paths = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let _ = this.update(cx, |this, cx| this.attach_paths(paths, cx));
        })
        .detach();
    }

    /// Files from the dialog or dropped on the thread.
    pub fn attach_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            let repos = cx.replica().repos.values().map(|repo| (repo.id.clone(), repo.path.clone()));
            let attachment = Attachment::of_path(path, repos.collect::<Vec<_>>());
            self.attach(attachment, cx);
        }
    }

    fn choices(&self, cx: &App) -> (Mode, Option<String>, Option<Effort>) {
        match self.thread.as_ref().and_then(|id| cx.replica().threads.get(id)) {
            Some(thread) => (
                thread.mode,
                thread.model.clone().or_else(|| cx.replica().settings.claude.model.clone()),
                thread.effort,
            ),
            None => (self.mode, self.model.clone(), self.effort),
        }
    }

    fn toggle_menu(&mut self, menu: MenuOpen, cx: &mut Context<Self>) {
        self.menu = (self.menu != Some(menu)).then_some(menu);
        cx.notify();
    }

    fn mode_menu(&self, selected: Mode, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new("modes").width(330.);
        for mode in Mode::ALL {
            let this = cx.weak_entity();
            menu = menu
                .item(words::mode(mode), move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.set_mode(mode, cx));
                })
                .detail(words::mode_detail(mode))
                .checked(mode == selected);
        }
        menu
    }

    fn model_menu(&self, selected: Option<&str>, effort: Option<Effort>, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let mut menu = Menu::new("models")
            .width(300.)
            .item(words::model(None), move |_, _, cx| {
                let _ = this.update(cx, |this, cx| this.set_model(None, cx));
            })
            .detail("From Claude Code settings")
            .checked(selected.is_none());
        let all = cx.replica().claude.models.clone();
        for model in models::offered(&all, selected, false) {
            let this = cx.weak_entity();
            let value = model.value.clone();
            menu = menu
                .item(model.name.clone(), move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.set_model(Some(value.clone()), cx));
                })
                .detail(model.text.clone())
                .checked(selected.is_some_and(|selected| model.is(selected)));
        }
        let efforts = std::iter::once(None).chain(models::efforts(selected, &all).into_iter().map(Some));
        for (at, level) in efforts.enumerate() {
            let this = cx.weak_entity();
            menu = menu
                .item(words::effort(level), move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.set_effort(level, cx));
                })
                .detail(words::effort_detail(level))
                .checked(level == effort);
            if at == 0 {
                menu = menu.apart();
            }
        }
        menu
    }

    fn suggestions(&self, suggest: &Suggest, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let rows = suggest.items.iter().enumerate().map(|(index, item)| {
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| {
                if let Some(suggest) = &mut this.suggest {
                    suggest.selected = index;
                }
                this.accept_suggestion(window, cx);
            });
            Row::new(("suggestion", index))
                .name(item.label.clone())
                .selected(index == suggest.selected)
                .start(match item.icon {
                    Some(glyph) => file_icon(glyph, false).into_any_element(),
                    None => icon(Icon::Skill).text_color(c.text_faint).into_any_element(),
                })
                .child(div().flex_none().max_w(px(220.)).truncate().child(item.label.clone()))
                .child(div().fill().truncate().type_small().text_color(c.text_faint).child(item.detail.clone()))
                .on_click(pick)
        });
        let rows: Vec<_> = rows.collect();
        div().floating(cx).occlude().absolute().left_0().right_0().bottom_full().mb(px(6.)).p(px(4.)).children(rows)
    }
}

fn placeholder(exists: bool, waiting: Waiting) -> &'static str {
    match (exists, waiting) {
        (false, _) => "Describe the task",
        (true, Waiting::Nothing) => "Ask, / for a skill, @ for a file",
        (true, Waiting::Permission) => "Enter allows, or tell Claude what to do",
        (true, Waiting::Plan) => "Enter runs the plan, or type changes",
        (true, Waiting::Question | Waiting::OwnAnswer) => "Your answer",
    }
}

/// The word that starts with `/` or `@` and that the cursor touches. A `/` counts only at the start of
/// a word, because a path contains some.
fn word_at(text: &str, cursor: usize) -> Option<(char, std::ops::Range<usize>)> {
    let before = text.get(..cursor)?;
    let start =
        before.rfind(char::is_whitespace).map_or(0, |at| at + before[at..].chars().next().map_or(1, char::len_utf8));
    let sign = before[start..].chars().next().filter(|sign| matches!(sign, '/' | '@'))?;
    if sign == '/' && before[start + 1..].contains('/') {
        return None;
    }
    Some((sign, start..cursor))
}

impl Focusable for Composer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let focused = self.input.focus_handle(cx).is_focused(window);
        let (mode, model, effort) = self.choices(cx);
        let working = self.is_working(cx);
        let is_empty = self.input.read(cx).value().is_empty() && self.attachments.is_empty();
        let close = {
            let this = cx.weak_entity();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                });
            }
        };
        let chips: Vec<AnyElement> = self
            .attachments
            .iter()
            .enumerate()
            .map(|(index, attachment)| {
                let this = cx.weak_entity();
                let remove = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| {
                        this.attachments.remove(index);
                        cx.notify();
                    });
                };
                chip(("chip", index), attachment, Some(Box::new(remove)), cx).into_any_element()
            })
            .collect();
        let send = cx.listener(|this, _: &ClickEvent, window, cx| this.submit(SendWhen::Now, window, cx));
        let stop = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ComposerEvent::Stop));
        let mode_toggle = cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_menu(MenuOpen::Mode, cx));
        let model_toggle = cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_menu(MenuOpen::Model, cx));
        let mode_menu = (self.menu == Some(MenuOpen::Mode)).then(|| self.mode_menu(mode, cx));
        let model_menu = (self.menu == Some(MenuOpen::Model)).then(|| self.model_menu(model.as_deref(), effort, cx));
        let suggest = self.suggest.as_ref().map(|suggest| self.suggestions(suggest, cx).into_any_element());
        div()
            .id("composer")
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::recall))
            .relative()
            .capture_key_down(cx.listener(Self::key))
            .capture_action(cx.listener(Self::paste))
            .col()
            .gap(px(8.))
            .pt(px(10.))
            .pb(px(8.))
            .pl(px(12.))
            .pr(px(10.))
            .rounded(px(size::RADIUS_CARD))
            .border_1()
            .border_color(if focused { c.text_faint } else { c.line_strong })
            .bg(c.raised)
            .children(suggest)
            .children(self.draft_note(cx))
            .when(!chips.is_empty(), |el| el.child(div().flex().flex_wrap().gap(px(6.)).children(chips)))
            .child(text_area(&self.input, "Message"))
            .child(
                div()
                    .row()
                    .gap(px(4.))
                    .child(
                        div()
                            .relative()
                            .ml(px(-6.))
                            .child(
                                Button::new("mode", words::mode(mode))
                                    .quiet()
                                    .after(Icon::ChevronDown)
                                    .on_click(mode_toggle),
                            )
                            .children(mode_menu.map(|menu| floating(Place::Above, menu, close.clone()))),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                Button::new(
                                    "model",
                                    words::model_and_effort(
                                        models::name(model.as_deref(), &cx.replica().claude.models),
                                        effort,
                                    ),
                                )
                                .quiet()
                                .after(Icon::ChevronDown)
                                .on_click(model_toggle),
                            )
                            .children(model_menu.map(|menu| floating(Place::Above, menu, close))),
                    )
                    .child(div().fill())
                    .child(
                        Button::icon("attach", Icon::Attach, "Attach file")
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx))),
                    )
                    .child(if working && is_empty {
                        Button::round("stop", Icon::Stop, "Stop Claude").on_click(stop)
                    } else {
                        Button::round("send", Icon::ArrowUp, "Send").on_click(send)
                    }),
            )
            .on_action(cx.listener(|_, _: &AddSelection, _, cx| cx.propagate()))
    }
}

type Remove = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What goes with a message: a file, some lines, a skill.
pub fn chip(id: impl Into<ElementId>, attachment: &Attachment, remove: Option<Remove>, cx: &App) -> impl IntoElement {
    let c = *cx.colors();
    let (file, text) = match attachment {
        Attachment::File { path, .. } => (Some(FileIcon::of(path)), words::file_name(path).to_string()),
        Attachment::Lines { path, from, to, .. } => {
            let name = words::file_name(path);
            let lines = if from == to { format!("line {from}") } else { format!("lines {from}–{to}") };
            (Some(FileIcon::of(name)), format!("{name}, {lines}"))
        }
        Attachment::Skill { name } => (None, name.clone()),
        Attachment::Image { path } | Attachment::Path { path } => {
            let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            (Some(FileIcon::of(&name)), name)
        }
    };
    let glyph = match file {
        Some(glyph) => file_icon(glyph, false).into_any_element(),
        None => icon(Icon::Skill).size(px(13.)).text_color(c.text_soft).into_any_element(),
    };
    div()
        .id(id)
        .test_support()
        .row()
        .gap(px(6.))
        .h(px(26.))
        .max_w(px(320.))
        .px(px(8.))
        .rounded(px(size::RADIUS))
        .bg(c.active)
        .child(glyph)
        .child(div().min_w_0().truncate().child(text.clone()))
        .when_some(remove, |el, remove| {
            el.pr(px(4.)).child(
                div()
                    .id("remove")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_label(format!("Remove {text}"))
                    .tab_index(0)
                    .p(px(3.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .child(icon(Icon::Close).size(px(12.)).text_color(c.text_soft))
                    .on_click(remove),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::word_at;

    #[test]
    fn a_sign_starts_a_search_only_at_the_start_of_a_word() {
        assert_eq!(word_at("/sim", 4), Some(('/', 0..4)));
        assert_eq!(word_at("voir @db.t", 10), Some(('@', 5..10)));
        assert_eq!(word_at("voir\u{a0}@db", 9), Some(('@', 6..9)));
        assert_eq!(word_at("src/main", 8), None);
        assert_eq!(word_at("/home/you", 9), None);
        assert_eq!(word_at("un mot", 6), None);
        assert_eq!(word_at("@search/db", 10), Some(('@', 0..10)));
    }
}
