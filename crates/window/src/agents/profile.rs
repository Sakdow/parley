//! The page of an agent: its face, its prompt, its model, its rights, and the steps that it does.

use super::{
    Shown,
    draw::blank_step,
    sheet::{self, Kept, Open},
};
use crate::{
    client::{Ask as _, News},
    crew, go, models, words,
};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use protocol::{Effort, Face, LEAD, Profile, Rights, StepList, WorkspaceId, replica::Touch};
use std::rc::Rc;
use ui::prelude::*;

/// The lines of the prompt. The field follows its text.
const ROWS: (usize, usize) = (1, 24);
const FACES: [Face; 9] = [
    Face::Lead,
    Face::Planner,
    Face::Writer,
    Face::Tester,
    Face::Reviewer,
    Face::Reader,
    Face::Ghost,
    Face::Star,
    Face::Box,
];

type RightOf = fn(&mut Rights) -> &mut bool;
const RIGHTS: [(&str, &str, RightOf); 5] = [
    ("can-edit", "Edit files", |rights| &mut rights.edit),
    ("can-copy", "Work in its own copy", |rights| &mut rights.own_copy),
    ("can-run", "Run commands", |rights| &mut rights.run),
    ("can-web", "Use the web", |rights| &mut rights.web),
    ("can-tools", "Use the tools of the workspace", |rights| &mut rights.tools),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Model,
    Effort,
    Workspace,
}

pub struct ProfilePage {
    kept: Kept<Profile>,
    /// No work uses it yet, so its id follows its name.
    fresh: bool,
    /// The one that the menu offers.
    workspace: Option<WorkspaceId>,
    name: Entity<InputState>,
    does: Entity<InputState>,
    prompt: Entity<TextareaState>,
    /// The text of the app. It shows while the profile has none of its own.
    text: String,
    menu: Option<Pick>,
    save: Task<()>,
    _read: Task<()>,
    _heard: [Subscription; 5],
}

impl EventEmitter<Open> for ProfilePage {}

impl ProfilePage {
    pub fn new(
        profile: Profile,
        workspace: Option<WorkspaceId>,
        fresh: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let name = sheet::line("Name of the agent", &profile.name, window, cx);
        let does = sheet::line("What it is for, in one line", &profile.does, window, cx);
        let prompt = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(ROWS.0, ROWS.1)
                .placeholder("Who it is, what it checks, what it never does")
                .default_value(profile.prompt.clone())
        });
        cx.new(|cx| {
            let heard = [
                cx.subscribe(&name, |this: &mut Self, name, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = name.read(cx).value().trim().to_string();
                        this.typed(|profile| profile.name = text, cx);
                    }
                }),
                cx.subscribe(&does, |this: &mut Self, does, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = does.read(cx).value().trim().to_string();
                        this.typed(|profile| profile.does = text, cx);
                    }
                }),
                cx.subscribe(&prompt, |this: &mut Self, prompt, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        let text = sheet::own_text(&prompt.read(cx).value(), &this.text);
                        this.typed(|profile| profile.prompt = text, cx);
                    }
                }),
                cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news: &News, window, cx| {
                    if matches!(news, News::Loaded | News::Touch(Touch::Shell)) {
                        this.hear(window, cx);
                    }
                }),
                cx.on_release(Self::leave),
            ];
            let text = sheet::app_text(Profile::is_of_the_app(&profile.id), format!("profile_{}", profile.id), cx);
            let read = cx.spawn_in(window, async move |this, cx| {
                let text = text.await;
                let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                    this.text = text;
                    this.fill(window, cx);
                });
            });
            Self {
                kept: Kept::new(profile, fresh),
                fresh,
                workspace,
                name,
                does,
                prompt,
                text: String::new(),
                menu: None,
                save: Task::ready(()),
                _read: read,
                _heard: heard,
            }
        })
    }

    pub fn id(&self) -> &str {
        &self.kept.now.id
    }

    fn is_own(&self) -> bool {
        !Profile::is_of_the_app(self.id())
    }

    fn shown_name(&self) -> String {
        if self.kept.now.name.is_empty() { "New profile".into() } else { self.kept.now.name.clone() }
    }

    /// Writes the profile in the fields.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self.kept.now.clone();
        sheet::set_line(&self.name, &profile.name, window, cx);
        sheet::set_line(&self.does, &profile.does, window, cx);
        let prompt = if profile.prompt.is_empty() { self.text.clone() } else { profile.prompt };
        if self.prompt.read(cx).value().trim() != prompt {
            self.prompt.update(cx, |field, cx| field.set_value(prompt, window, cx));
        }
        cx.notify();
    }

    fn hear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match cx.replica().settings.crew.profile(self.id()) {
            Some(profile) => {
                if self.kept.hear(profile) {
                    self.fill(window, cx);
                }
            }
            None if !self.kept.waits() => cx.emit(Open::Gone),
            None => {}
        }
        cx.notify();
    }

    fn typed(&mut self, change: impl FnOnce(&mut Profile), cx: &mut Context<Self>) {
        change(&mut self.kept.now);
        self.save = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(sheet::TYPING).await;
            let _ = this.update(cx, Self::send);
        });
        cx.notify();
    }

    fn picked(&mut self, change: impl FnOnce(&mut Profile), cx: &mut Context<Self>) {
        change(&mut self.kept.now);
        self.menu = None;
        self.send(cx);
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let old = self.kept.now.id.clone();
        self.keep(cx);
        if self.id() != old {
            cx.emit(Open::Renamed(Shown::Profile(self.id().into())));
        }
    }

    fn keep(&mut self, cx: &mut App) {
        let Some(profile) = self.kept.take() else { return };
        let named = self.fresh && !profile.name.is_empty();
        let mut id = profile.id.clone();
        sheet::change(cx, |crew| {
            crew.keep_profile(profile.clone());
            if named {
                id = crew.name_profile(&profile.id, &profile.name);
            }
        });
        self.kept.both(|profile| profile.id.clone_from(&id));
    }

    /// The page goes away with what the user wrote last. A new profile that has nothing goes with it.
    fn leave(&mut self, cx: &mut App) {
        let Profile { name, does, prompt, id, .. } = &self.kept.now;
        if self.fresh && [name, does, prompt].iter().all(|text| text.is_empty()) {
            sheet::change(cx, |crew| crew.drop_profile(id));
        } else {
            self.keep(cx);
        }
    }

    /// Puts back the profile as it came with the app.
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = Profile::all_of_the_app().into_iter().find(|first| first.id == self.id());
        let Some(first) = first else { return };
        self.keep(cx);
        let undo = sheet::undo(None, cx);
        go::tell(format!("{} is as it came", first.name), Some(("Undo", undo)), window, cx);
        self.kept.now = first;
        self.send(cx);
        self.fill(window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self.kept.now.clone();
        self.keep(cx);
        let has_steps = !self.steps(cx).is_empty();
        let name = self.shown_name();
        let text =
            if has_steps { format!("{name} deleted. Its steps go to Writer.") } else { format!("{name} deleted") };
        let undo = sheet::undo(Some(Shown::Profile(profile.id.clone())), cx);
        go::tell(text, Some(("Undo", undo)), window, cx);
        sheet::change(cx, |crew| crew.drop_profile(&profile.id));
        self.fresh = false;
        self.kept.forget();
        cx.emit(Open::Show(Shown::Profile("writer".into())));
    }

    fn copy(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let prompt = self.prompt.read(cx).value().trim().to_string();
        let profile = self.kept.now.clone();
        let name = format!("{} 2", self.shown_name());
        cx.emit(Open::NewProfile(Box::new(Profile { name, prompt, ..profile })));
    }

    /// The steps that it does, with the names of the lists that have them.
    fn steps(&self, cx: &App) -> Vec<(protocol::StepModel, String)> {
        let crew = &cx.replica().settings.crew;
        let steps = crew.steps().into_iter().filter(|step| step.profile == self.id());
        let lists = |id: &str| words::join(crew.lists_of(id).into_iter().map(|list: StepList| list.name));
        steps.map(|step| (step.clone(), lists(&step.id))).collect()
    }

    fn model_of_settings(cx: &App) -> String {
        let model = cx.replica().settings.claude.model.as_deref();
        format!("{}, from the settings", models::name(model, &cx.replica().claude.models))
    }

    fn effort_of_settings(cx: &App) -> String {
        format!("{}, from the settings", words::effort(cx.replica().settings.claude.effort))
    }

    fn now(&self, pick: Pick, cx: &App) -> (&'static str, String) {
        let profile = &self.kept.now;
        match pick {
            Pick::Model => {
                let own = profile.model.as_deref().map(|own| models::name(Some(own), &cx.replica().claude.models));
                ("Model", own.unwrap_or_else(|| Self::model_of_settings(cx)))
            }
            Pick::Effort => {
                let own = profile.effort.map(|own| words::effort(Some(own)).to_string());
                ("Effort", own.unwrap_or_else(|| Self::effort_of_settings(cx)))
            }
            Pick::Workspace => {
                let here = if profile.workspace.is_none() { "Every workspace" } else { "This workspace" };
                ("Known in", here.into())
            }
        }
    }

    fn menu(&self, pick: Pick, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let set = move |change: Rc<dyn Fn(&mut Profile)>| {
            let this = this.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.picked(|profile| change(profile), cx));
            }
        };
        let profile = &self.kept.now;
        match pick {
            Pick::Model => {
                let first = Menu::new("profile-models")
                    .width(280.)
                    .item(Self::model_of_settings(cx), set(Rc::new(|profile| profile.model = None)))
                    .checked(profile.model.is_none());
                let chosen = profile.model.as_deref();
                models::offered(&cx.replica().claude.models, chosen, false).into_iter().fold(first, |menu, model| {
                    let value = model.value.clone();
                    menu.item(model.name.clone(), set(Rc::new(move |profile| profile.model = Some(value.clone()))))
                        .checked(chosen.is_some_and(|chosen| model.is(chosen)))
                })
            }
            Pick::Effort => {
                let first = Menu::new("profile-efforts")
                    .width(260.)
                    .item(Self::effort_of_settings(cx), set(Rc::new(|profile| profile.effort = None)))
                    .checked(profile.effort.is_none());
                Effort::ALL.into_iter().fold(first, |menu, effort| {
                    let set = set(Rc::new(move |profile| profile.effort = Some(effort)));
                    menu.item(words::effort(Some(effort)), set).checked(profile.effort == Some(effort))
                })
            }
            Pick::Workspace => {
                let menu = Menu::new("profile-workspaces")
                    .width(240.)
                    .item("Every workspace", set(Rc::new(|profile| profile.workspace = None)))
                    .checked(profile.workspace.is_none());
                let here = profile.workspace.clone().or_else(|| self.workspace.clone());
                here.into_iter().fold(menu, |menu, here| {
                    let set = set(Rc::new(move |profile| profile.workspace = Some(here.clone())));
                    menu.item("This workspace", set).checked(profile.workspace.is_some())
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
        with_menu(choice_line(("profile-pick", pick as usize), name, now, toggle, cx), menu).into_any_element()
    }

    fn face(&self, cx: &mut Context<Self>) -> FacePicker {
        let (profile, this) = (&self.kept.now, cx.weak_entity());
        let hued = this.clone();
        FacePicker::new(crew::shape(profile.face), profile.hue.map(usize::from))
            .on_shape(move |shape, _, cx| {
                let Some(face) = FACES.into_iter().find(|face| crew::shape(*face) == shape) else { return };
                let _ = this.update(cx, |this, cx| this.picked(|profile| profile.face = face, cx));
            })
            .on_hue(move |hue, _, cx| {
                let hue = hue.and_then(|hue| u8::try_from(hue).ok());
                let _ = hued.update(cx, |this, cx| this.picked(|profile| profile.hue = hue, cx));
            })
    }

    fn step_lines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let steps = self.steps(cx);
        let mut lines = Vec::new();
        if steps.is_empty() {
            lines.push(split_none("No step uses it yet.", cx).into_any_element());
        }
        lines.extend(steps.into_iter().map(|(step, lists)| {
            let id = step.id.clone();
            let open = cx.listener(move |_, _: &ClickEvent, _, cx| cx.emit(Open::Show(Shown::Step(id.clone()))));
            PickLine::new(SharedString::from(format!("does-{}", step.id)), step.name.clone())
                .icon(crew::sign(step.sign))
                .side(if lists.is_empty() { "In no list yet".to_string() } else { lists })
                .goes()
                .on_click(open)
                .into_any_element()
        }));
        let add = cx.listener(|this, _: &ClickEvent, _, cx| {
            cx.emit(Open::NewStep(Box::new(blank_step(this.id()))));
        });
        lines.push(PickLine::add("add-step", "New step with this agent").on_click(add).into_any_element());
        lines
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let id = self.id().to_string();
        let is_own = self.is_own();
        let talk = (is_own && !self.kept.now.name.is_empty()).then(|| {
            let ask = go::Target::Ask(format!("Use the agent `{id}` to "));
            Button::new("talk-to", "Talk to it").on_click(go::go(ask)).into_any_element()
        });
        let copy = Button::new("copy-profile", "Duplicate").on_click(cx.listener(Self::copy));
        let copy = if talk.is_some() { copy.quiet() } else { copy }.into_any_element();
        let is_changed = !is_own && !Profile::all_of_the_app().contains(&self.kept.now);
        let reset = is_changed.then(|| {
            let reset = cx.listener(|this, _: &ClickEvent, window, cx| this.reset(window, cx));
            Button::new("reset-profile", "Back to the original").quiet().on_click(reset).into_any_element()
        });
        let delete = is_own.then(|| {
            let delete = cx.listener(|this, _: &ClickEvent, window, cx| this.delete(window, cx));
            Button::new("delete-profile", "Delete").quiet().on_click(delete).into_any_element()
        });
        sheet_foot(talk.into_iter().chain([copy]), reset.into_iter().chain(delete), cx)
    }
}

impl Focusable for ProfilePage {
    /// A new profile starts with its name.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.kept.now.name.is_empty() { self.name.focus_handle(cx) } else { self.prompt.focus_handle(cx) }
    }
}

impl Render for ProfilePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.profile").entered();
        let profile = self.kept.now.clone();
        let name = name_field(&self.name, "Name of the agent", window, cx);
        let does = detail_field(&self.does, "What it is for", window, cx);
        // Nobody chooses the leader.
        let does = match profile.id == LEAD {
            true => does,
            false => noted(does, "Claude reads this line when it wants an agent. Keep it short.", cx),
        };
        let does = does.into_any_element();
        let file = words::path(&cx.replica().settings_file.path);
        let mut parts = vec![
            sheet_head(sheet_face(crew::face(&profile)), name, Some(does)).into_any_element(),
            self.face(cx).into_any_element(),
            sheet_title("Its prompt", None, cx).into_any_element(),
            prompt_box(&self.prompt, "Its prompt", window, cx).into_any_element(),
            prompt_foot("Only this agent receives it. The step then says what to do.", file, cx).into_any_element(),
        ];
        // The leader is the conversation itself. The settings and the message box give its model and its rights.
        if profile.id != LEAD {
            let choices = [Pick::Model, Pick::Effort, Pick::Workspace].map(|pick| self.choice(pick, cx));
            parts.push(sheet_choices(choice_grid(choices)).into_any_element());
            parts.push(sheet_title("It can", None, cx).into_any_element());
            let mut rights = profile.rights;
            let can = RIGHTS.map(|(id, name, right)| {
                let this = cx.weak_entity();
                let toggle = move |on: bool, _: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.picked(|profile| *right(&mut profile.rights) = on, cx));
                };
                switch_line(id, name, *right(&mut rights), toggle, cx)
            });
            parts.push(choice_grid(can).into_any_element());
        }
        parts.push(sheet_title("Steps that it does", None, cx).into_any_element());
        parts.push(sheet_lines(self.step_lines(cx)).into_any_element());
        parts.push(self.foot(cx).into_any_element());
        sheet_page("profile-page", "Profile", parts)
    }
}
