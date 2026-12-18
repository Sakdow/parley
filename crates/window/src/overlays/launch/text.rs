//! The text that Claude receives for this review: the user changes it for this review or for all the next ones.

use super::PATIENCE;
use crate::{
    client::Ask as _,
    go::Close,
    keys,
    texts::{
        check::expand,
        draw::problem_link,
        editor::{Changed, TextEditor},
        general, say,
    },
    words,
};
use gpui_kit::{
    accesskit::Role,
    component::input::{EditorState, GutterStyle},
};
use protocol::{Command, PromptInfo, Query, Reply, ReviewLaunch};
use ui::prelude::*;

const HEAD: f32 = 45.;
const FOOT: f32 = 45.;
/// Without this value, Claude has nothing to prove.
const OBJECTIVES: &str = "objectives";

/// The text of one review.
#[derive(Debug, Clone, PartialEq)]
pub struct Once {
    pub typed: String,
    /// The same text with the one of all the repositories in it. The engine does not add it to the text of one review.
    pub sent: String,
}

pub enum Done {
    /// `None` gives the usual text.
    Chosen(Option<Once>),
    Left,
}

enum View {
    Text,
    Asked { is_slow: bool },
    Ready(Entity<EditorState>),
    Failed(String),
}

pub struct SentText {
    prompt: PromptInfo,
    launch: ReviewLaunch,
    /// The repository of the pull request, if it has its own text.
    repo: Option<String>,
    /// The text when the user opened it.
    start: String,
    editor: Entity<TextEditor>,
    view: View,
    focus: FocusHandle,
    /// The user leaves and did not keep the changes yet.
    leaving: bool,
    saving: bool,
    preview: Task<()>,
    _typed: Subscription,
}

impl EventEmitter<Done> for SentText {}

impl SentText {
    pub fn new(
        prompt: PromptInfo,
        launch: ReviewLaunch,
        once: Option<Once>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let slug = cx.replica().pulls.get(&launch.pull).map(|pull| pull.slug.clone());
            let repo = slug.filter(|slug| prompt.repos.contains_key(slug));
            let editor = TextEditor::new(0., window, cx);
            let typed = cx.subscribe(&editor, |this: &mut Self, _, _: &Changed, cx| {
                this.leaving = false;
                cx.notify();
            });
            let mut this = Self {
                prompt,
                launch,
                repo,
                start: String::new(),
                editor,
                view: View::Text,
                focus: cx.focus_handle(),
                leaving: false,
                saving: false,
                preview: Task::ready(()),
                _typed: typed,
            };
            this.start = once.map_or_else(|| this.saved().to_string(), |once| once.typed);
            let (start, prompt) = (this.start.clone(), &this.prompt);
            let above = this.repo.is_some().then(|| general(prompt).to_string());
            this.editor.update(cx, |editor, cx| editor.open(&start, &prompt.values, above, window, cx));
            this
        })
    }

    /// The text of this repository for all its reviews.
    fn saved(&self) -> &str {
        let own = self.repo.as_ref().and_then(|repo| self.prompt.repos.get(repo));
        own.map_or_else(|| general(&self.prompt), String::as_str)
    }

    fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text(cx)
    }

    fn sent(&self, text: &str) -> String {
        if self.repo.is_some() { expand(text, general(&self.prompt)) } else { text.to_string() }
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.text(cx) != self.start
    }

    fn is_right(&self, cx: &App) -> bool {
        let verdict = self.editor.read(cx).verdict();
        verdict.problem.is_none() && !verdict.missing.iter().any(|name| name == OBJECTIVES)
    }

    fn can_use(&self, cx: &App) -> bool {
        self.is_right(cx) && !self.saving && self.is_changed(cx)
    }

    fn can_save(&self, cx: &App) -> bool {
        self.is_right(cx) && !self.saving && self.text(cx) != self.saved()
    }

    fn use_once(&mut self, cx: &mut Context<Self>) {
        if self.can_use(cx) {
            let typed = self.text(cx);
            let once = Once { sent: self.sent(&typed), typed };
            cx.emit(Done::Chosen(Some(once).filter(|once| once.typed != self.saved())));
        }
    }

    /// The editor stays open if the engine refuses, so the user loses no word.
    fn use_always(&mut self, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        self.saving = true;
        let save = Command::SavePrompt { key: self.prompt.key.clone(), repo: self.repo.clone(), text: self.text(cx) };
        let answer = cx.command_result(save);
        cx.spawn(async move |this, cx| {
            let is_saved = answer.await.is_ok();
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                if is_saved {
                    cx.emit(Done::Chosen(None));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        if self.is_changed(cx) && !self.leaving {
            self.leaving = true;
            cx.notify();
        } else {
            cx.emit(Done::Left);
        }
    }

    fn stay(&mut self, cx: &mut Context<Self>) {
        self.leaving = false;
        cx.notify();
    }

    fn show_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.view = View::Text;
        self.preview = Task::ready(());
        self.editor.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// Each objective has its own message. The first one is enough to read the text.
    fn show_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut launch = self.launch.clone();
        launch.objectives.truncate(1);
        launch.prompt = Some(self.sent(&self.text(cx)));
        let answer = cx.ask(Query::ReviewPrompt(launch));
        self.view = View::Asked { is_slow: false };
        self.focus.focus(window, cx);
        self.preview = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.view = match answer {
                    Ok(Reply::Text(text)) => View::Ready(cx.new(|cx| {
                        let state = EditorState::new(window, cx).language("markdown").soft_wrap(true);
                        state.indent_guides(false).folding(false).default_value(text)
                    })),
                    Ok(_) => return,
                    Err(refusal) => {
                        let (advice, detail) = words::refusal(&refusal);
                        View::Failed(words::join([advice.into(), detail]))
                    }
                };
                cx.notify();
            });
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            let _ = this.update(cx, |this, cx| {
                if let View::Asked { is_slow } = &mut this.view {
                    *is_slow = true;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary(cx) {
            self.use_once(cx);
            cx.stop_propagation();
        }
    }

    fn close(&mut self, _: &Close, _: &mut Window, cx: &mut Context<Self>) {
        if self.leaving { self.stay(cx) } else { self.leave(cx) }
    }

    fn head(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let pick = cx.listener(|this, view: &usize, window, cx| match view {
            0 => this.show_text(window, cx),
            _ => this.show_preview(window, cx),
        });
        let is_text = matches!(self.view, View::Text);
        let view = Segmented::new("sent-view", (!is_text).into()).option("Texte").option("Aperçu");
        let has_problem = self.editor.read(cx).verdict().problem.is_some();
        let view = if has_problem { view.off("Le texte a une erreur") } else { view };
        let back = cx.listener(|this, _: &ClickEvent, _, cx| this.leave(cx));
        div()
            .row()
            .flex_none()
            .h(px(HEAD))
            .gap(px(8.))
            .pl(px(8.))
            .pr(px(12.))
            .border_b_1()
            .border_color(c.line)
            .child(Button::icon("sent-back", Icon::ChevronLeft, "Revenir aux objectifs").key("Échap").on_click(back))
            .child(div().fill().truncate().strong().child("Texte envoyé à Claude"))
            .child(view.on_pick(move |view, window, cx| pick(&view, window, cx)))
    }

    fn body(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        match &self.view {
            View::Text => self.editor.clone().into_any_element(),
            View::Asked { is_slow } => {
                let text = is_slow.then_some("Préparation de l’aperçu");
                div().p(px(16.)).text_color(c.text_faint).children(text).into_any_element()
            }
            View::Ready(state) => div()
                .id("preview")
                .test_support()
                .size_full()
                .pt(px(8.))
                .bg(c.pane)
                .child(
                    code_editor(state, "Aperçu du texte", cx)
                        .readonly(true)
                        .gutter_style(GutterStyle::default().with_gap(px(14.))),
                )
                .into_any_element(),
            View::Failed(reason) => {
                let again = cx.listener(|this, _: &ClickEvent, window, cx| this.show_preview(window, cx));
                Empty::new(Icon::Warning, "L’aperçu ne vient pas", reason.clone())
                    .child(Button::new("preview-again", "Réessayer").on_click(again))
                    .into_any_element()
            }
        }
    }

    /// What blocks the text, then what it loses, then what the two buttons do.
    fn note(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let editor = self.editor.read(cx);
        let note = div()
            .id("sent-note")
            .test_support()
            .role(Role::Status)
            .row()
            .fill()
            .gap(px(8.))
            .type_small()
            .text_color(c.text_soft);
        let warning = |color: Hsla| icon(Icon::Warning).size(px(size::ICON_SMALL)).flex_none().text_color(color);
        let line = |text: String| div().fill().truncate().child(text);
        if let Some(problem) = &editor.verdict().problem {
            let text = say::problem(problem);
            let show = cx.listener(|this, _: &ClickEvent, window, cx| {
                this.editor.update(cx, |editor, cx| editor.show_problem(window, cx));
            });
            return note.child(warning(c.signal_text)).child(problem_link(text, show, cx)).into_any_element();
        }
        if !self.is_right(cx) {
            let text = "Sans {{objectives}}, Claude n’a rien à prouver".to_string();
            return note
                .aria_label(text.clone())
                .text_color(c.signal_text)
                .child(warning(c.signal_text))
                .child(line(text))
                .into_any_element();
        }
        if let Some(missing) = editor.missing() {
            return note
                .aria_label(missing.clone())
                .child(warning(c.text_faint))
                .child(line(missing))
                .into_any_element();
        }
        let text = match (&self.view, &self.repo) {
            (View::Ready(_), _) => match self.launch.objectives.len() {
                0 => "Coche un objectif pour le voir dans le texte".to_string(),
                1 => "Le message que Claude reçoit".to_string(),
                count => format!("Le premier des {count} messages, un par objectif"),
            },
            (_, Some(repo)) => format!("« Toujours » change le texte de {}", words::file_name(repo)),
            (_, None) => "« Toujours » change le texte de tous les repos".to_string(),
        };
        note.aria_label(text.clone()).text_color(c.text_faint).child(line(text)).into_any_element()
    }

    fn foot(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let foot =
            div().row().flex_none().h(px(FOOT)).gap(px(6.)).pl(px(16.)).pr(px(12.)).border_t_1().border_color(c.line);
        if self.leaving {
            let stay = cx.listener(|this, _: &ClickEvent, _, cx| this.stay(cx));
            let leave = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(Done::Left));
            return foot
                .child(div().fill().truncate().child("Abandonner tes changements ?"))
                .child(Button::new("sent-stay", "Continuer").quiet().key("Échap").on_click(stay))
                .child(Button::new("sent-leave", "Abandonner").on_click(leave));
        }
        let always = cx.listener(|this, _: &ClickEvent, _, cx| this.use_always(cx));
        let once = cx.listener(|this, _: &ClickEvent, _, cx| this.use_once(cx));
        let button = Button::new("sent-once", "Utiliser pour cette review")
            .key(keys::fixed("secondary-enter", cx))
            .on_click(once);
        let button = if self.can_use(cx) { button.primary() } else { button.disabled(true) };
        foot.child(self.note(cx))
            .child(
                Button::new("sent-always", "Utiliser toujours")
                    .quiet()
                    .disabled(!self.can_save(cx) && !self.saving)
                    .busy(self.saving)
                    .on_click(always),
            )
            .child(button)
    }
}

impl Focusable for SentText {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

impl Render for SentText {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sent-text")
            .role(Role::Group)
            .aria_label("Texte envoyé à Claude")
            .track_focus(&self.focus)
            .col()
            .size_full()
            .min_h_0()
            .capture_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::close))
            .child(self.head(cx))
            .child(div().flex_1().min_h_0().child(self.body(cx)))
            .child(self.foot(cx))
    }
}
