use super::{Load, Texts, has_scope, own, say};
use crate::{keys, words};
use gpui_kit::accesskit::Role;
use protocol::{PromptGroup, PromptInfo};
use ui::prelude::*;

const LIST: f32 = 280.;
const HEAD: f32 = 58.;
const FOOT: f32 = 45.;

impl Texts {
    /// The place of a text among the children of the list, where each group has a title.
    pub(super) fn child_of(&self, at: usize) -> usize {
        let groups = self.prompts[..=at].windows(2).filter(|two| two[0].group != two[1].group).count();
        at + groups + 1
    }

    /// A point: full for a text of the user, empty for a text that is not saved.
    fn mark(&self, prompt: &PromptInfo) -> Option<(Dot, &'static str)> {
        let is_draft = self.drafts.keys().any(|(key, _)| *key == prompt.key);
        let is_own = prompt.general.is_some() || !prompt.repos.is_empty();
        match (is_draft, is_own) {
            (true, _) => Some((Dot::new(Tone::Text).hollow(), "pas enregistré")),
            (false, true) => Some((Dot::new(Tone::Plain), "modifié")),
            (false, false) => None,
        }
    }

    fn item(&self, prompt: &PromptInfo, has_keyboard: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let on = prompt.key == self.place.0;
        let is_code = prompt.group == PromptGroup::Tools;
        let mark = self.mark(prompt);
        let name =
            words::join([prompt.title.clone(), mark.as_ref().map(|(_, word)| (*word).into()).unwrap_or_default()]);
        let key = prompt.key.clone();
        let show = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.list.focus(window, cx);
            this.show(key.clone(), window, cx);
        });
        div()
            .id(SharedString::from(format!("prompt-{}", prompt.key)))
            .test_support()
            .role(Role::ListItem)
            .aria_label(name)
            .aria_selected(on)
            .row()
            .flex_none()
            .gap(px(8.))
            .h(px(size::TREE_ROW))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(if on && has_keyboard { c.link } else { c.line.opacity(0.) })
            .cursor_pointer()
            .text_color(if on { c.text } else { c.text_soft })
            .when_else(on, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .child(div().fill().truncate().when(is_code, |el| el.type_code()).child(prompt.title.clone()))
            .children(mark.map(|(dot, word)| {
                div().id("mark").flex_none().py(px(6.)).pl(px(6.)).tooltip(tip(upper(word))).child(dot)
            }))
            .on_click(show)
            .into_any_element()
    }

    fn list(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let has_keyboard = self.list.is_focused(window);
        let mut rows = Vec::with_capacity(self.prompts.len() + 8);
        let mut group = None;
        for prompt in &self.prompts {
            if group.replace(prompt.group) != Some(prompt.group) {
                let title = section_title(say::group(prompt.group), div(), cx);
                rows.push(title.flex_none().px(px(9.)).pt(px(14.)).pb(px(4.)).into_any_element());
            }
            rows.push(self.item(prompt, has_keyboard, cx));
        }
        div()
            .id("prompts")
            .test_support()
            .role(Role::List)
            .aria_label("Textes")
            .track_focus(&self.list.clone().tab_stop(true))
            .track_scroll(&self.scroll)
            .flex_none()
            .col()
            .w(px(LIST))
            .h_full()
            .px(px(8.))
            .pb(px(12.))
            .border_r_1()
            .border_color(c.line)
            .overflow_y_scroll()
            .children(rows)
    }

    fn scope(&self, prompt: &PromptInfo, cx: &mut Context<Self>) -> Div {
        let repos = self.repos(cx);
        let name = |slug: &str| {
            repos.iter().find(|(known, _)| known == slug).map_or_else(|| slug.to_string(), |(_, name)| name.clone())
        };
        let label = self.repo().map_or_else(|| "Tous les repos".into(), name);
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.choosing = !this.choosing;
            cx.notify();
        });
        let menu = self.choosing.then(|| {
            let this = cx.weak_entity();
            let choose = |repo: Option<String>| {
                let this = this.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| this.choose(repo.clone(), window, cx));
                }
            };
            let menu = Menu::new("scopes").width(260.);
            let menu = menu.item("Tous les repos", choose(None)).checked(self.repo().is_none());
            let menu = repos.iter().fold(menu, |menu, (slug, name)| {
                let menu = menu.item(name.clone(), choose(Some(slug.clone()))).checked(self.repo() == Some(slug));
                if prompt.repos.contains_key(slug) { menu.detail("A son propre texte") } else { menu }
            });
            let this = this.clone();
            floating(Place::BelowRight, menu, move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.choosing = false;
                    cx.notify();
                });
            })
        });
        let button = Button::new("scope", label).after(Icon::ChevronDown).tip("Où ce texte sert").on_click(toggle);
        div().relative().flex_none().child(button).children(menu)
    }

    fn head(&self, prompt: &PromptInfo, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let pick = cx.listener(|this, view: &usize, _, cx| {
            this.comparing = false;
            if *view == 1 {
                this.compare(cx);
            }
            cx.notify();
        });
        let view = Segmented::new("text-view", self.comparing.into()).option("Texte").option("Différences");
        let view = if self.differs { view } else { view.off("Rien n’a changé") };
        div()
            .row()
            .flex_none()
            .h(px(HEAD))
            .gap(px(10.))
            .pl(px(16.))
            .pr(px(12.))
            .border_b_1()
            .border_color(c.line)
            .child(two_lines(div().truncate().strong().child(prompt.title.clone()), prompt.about.clone(), cx))
            .when(has_scope(prompt), |el| el.child(self.scope(prompt, cx)))
            .child(view.on_pick(move |view, window, cx| pick(&view, window, cx)))
    }

    /// What the text of one repository does with the one of all the repositories.
    fn scope_note(&self, prompt: &PromptInfo, cx: &App) -> Option<Div> {
        let c = *cx.colors();
        let repo = self.repo()?;
        let text = if own(prompt, Some(repo)).is_some() || self.is_changed() {
            "{{general}} est le texte de tous les repos. Si tu l’enlèves, ce repo ne le reçoit plus."
        } else {
            "Ce repo suit le texte de tous les repos. Ajoute ici ce qui lui est propre."
        };
        Some(
            div()
                .flex_none()
                .px(px(16.))
                .py(px(8.))
                .border_b_1()
                .border_color(c.line)
                .type_small()
                .text_color(c.text_soft)
                .child(text),
        )
    }

    /// What the user must know before the save: what blocks it, then what it loses.
    fn note(&self, prompt: &PromptInfo, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let editor = self.editor.read(cx);
        let note = div()
            .id("text-note")
            .test_support()
            .role(Role::Status)
            .row()
            .fill()
            .gap(px(8.))
            .type_small()
            .text_color(c.text_soft);
        let warning = || icon(Icon::Warning).size(px(size::ICON_SMALL)).flex_none();
        if let Some(problem) = &editor.verdict().problem {
            let show = cx.listener(|this, _: &ClickEvent, window, cx| {
                this.comparing = false;
                this.editor.update(cx, |editor, cx| editor.show_problem(window, cx));
            });
            let text = say::problem(problem);
            let link = problem_link(text, show, cx);
            return note.child(warning().text_color(c.signal_text)).child(link).into_any_element();
        }
        if let Some(missing) = editor.missing() {
            return note
                .aria_label(missing.clone())
                .child(warning().text_color(c.text_faint))
                .child(div().fill().truncate().child(missing))
                .into_any_element();
        }
        if self.has_moved() {
            let text = "Ce texte a changé hors de l’app. « Enregistrer » le remplace par le tien.";
            return note
                .aria_label(text)
                .child(warning().text_color(c.text_faint))
                .child(div().fill().truncate().child(text))
                .into_any_element();
        }
        if self.comparing {
            let with = if self.repo().is_some() { "de tous les repos" } else { "d’origine" };
            return note.text_color(c.text_faint).child(format!("Comparé au texte {with}")).into_any_element();
        }
        let is_own = self.repo().is_none() && prompt.general.is_some();
        note.when(is_own, |el| {
            el.child(
                div().fill().truncate().text_ellipsis_start().text_color(c.text_faint).child(words::path(&prompt.file)),
            )
        })
        .into_any_element()
    }

    fn foot(&self, prompt: &PromptInfo, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let revert = cx.listener(|this, _: &ClickEvent, window, cx| this.revert(window, cx));
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| this.cancel(window, cx));
        let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save(window, cx));
        let button =
            Button::new("save", "Enregistrer").key(keys::fixed("secondary-s", cx)).busy(self.saving).on_click(save);
        let save = if self.can_save(cx) || self.saving { button.primary() } else { button.disabled(true) };
        let back = match self.repo() {
            Some(_) => "Revenir au texte de tous les repos",
            None => "Revenir au texte d’origine",
        };
        div()
            .row()
            .flex_none()
            .h(px(FOOT))
            .gap(px(6.))
            .pl(px(16.))
            .pr(px(12.))
            .border_t_1()
            .border_color(c.line)
            .child(self.note(prompt, cx))
            .when(self.differs, |el| el.child(Button::new("revert", back).quiet().on_click(revert)))
            .when(self.is_changed(), |el| el.child(Button::new("cancel", "Annuler").quiet().on_click(cancel)))
            .child(save)
    }

    fn body(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(prompt) = self.prompt() else {
            return Empty::new(Icon::File, "Aucun texte", "Cette version de l’app n’a pas de texte à régler.")
                .into_any_element();
        };
        let text = if self.comparing {
            div().flex_1().min_h_0().child(self.diff.clone())
        } else {
            div().flex_1().min_h_0().child(self.editor.clone())
        };
        div()
            .flex()
            .size_full()
            .child(self.list(window, cx))
            .child(
                div()
                    .col()
                    .fill()
                    .h_full()
                    .child(self.head(prompt, cx))
                    .children(self.scope_note(prompt, cx))
                    .child(text)
                    .child(self.foot(prompt, cx)),
            )
            .into_any_element()
    }
}

fn upper(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The sentence of a problem. A click shows its place.
pub fn problem_link(text: String, show: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, cx: &App) -> AnyElement {
    let c = *cx.colors();
    div()
        .id("problem")
        .test_support()
        .role(Role::Button)
        .aria_label(text.clone())
        .tab_index(0)
        .min_w_0()
        .truncate()
        .text_color(c.signal_text)
        .cursor_pointer()
        .hover(|s| s.underline())
        .focus_visible(|s| s.underline())
        .on_click(show)
        .child(text)
        .into_any_element()
}

impl Render for Texts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.texts").entered();
        let body = match &self.load {
            Load::Started => div().into_any_element(),
            Load::Slow => {
                div().p(px(16.)).text_color(cx.colors().text_faint).child("Chargement des textes").into_any_element()
            }
            Load::Failed(reason) => {
                let again = cx.listener(|this, _: &ClickEvent, window, cx| this.start(window, cx));
                Empty::new(Icon::Warning, "Les textes ne viennent pas", reason.clone())
                    .child(Button::new("again", "Réessayer").on_click(again))
                    .into_any_element()
            }
            Load::Ready => self.body(window, cx),
        };
        div()
            .id("texts")
            .role(Role::Main)
            .aria_label("Textes envoyés par l’app")
            .size_full()
            .overflow_hidden()
            .type_body()
            .text_color(cx.colors().text)
            .capture_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::close))
            .child(body)
    }
}
