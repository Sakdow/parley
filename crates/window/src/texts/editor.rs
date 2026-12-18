//! A text with its values: the editor, what is wrong while the user types, and the values to insert.

use super::{
    check::{GENERAL, Verdict, check, place, tags},
    say,
};
use gpui_kit::{
    accesskit::Role,
    component::input::{
        EditorState, GutterStyle, InputEvent, RangeDecoration, RangeDecorationCollection, TextDecoration,
        TextDecorationCollection,
    },
};
use protocol::PromptValue;
use ui::{Design, prelude::*};

const VALUES: f32 = 232.;
/// The height of the values when they are below the text.
const BELOW: f32 = 168.;

/// The text is not the same.
pub struct Changed;

pub struct TextEditor {
    state: Entity<EditorState>,
    values: Vec<PromptValue>,
    /// The text of all the repositories, if this one is for one repository.
    general: Option<String>,
    verdict: Verdict,
    /// In a narrower window, the values go below the text.
    room: f32,
    tags: TextDecorationCollection,
    wrong: RangeDecorationCollection,
    _events: [Subscription; 2],
}

impl EventEmitter<Changed> for TextEditor {}

impl TextEditor {
    pub fn new(room: f32, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let state = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("markdown")
                    .soft_wrap(true)
                    .indent_guides(false)
                    .folding(false)
                    .active_line_only_when_focused(true)
            });
            let (tags, wrong) = state.update(cx, |state, cx| {
                (
                    state.create_decorations_collection(Vec::new(), cx),
                    state.create_range_decorations_collection(Vec::new(), cx),
                )
            });
            let events = [
                cx.subscribe(&state, |this: &mut Self, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.read(cx);
                        cx.emit(Changed);
                    }
                }),
                cx.observe_global::<Design>(|this, cx| this.read(cx)),
            ];
            let (values, general, verdict) = (Vec::new(), None, Verdict::default());
            Self { state, values, general, verdict, room, tags, wrong, _events: events }
        })
    }

    /// Opens another text. The history of the edits starts again.
    pub fn open(
        &mut self,
        text: &str,
        values: &[PromptValue],
        general: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let about = || PromptValue { name: GENERAL.into(), about: "Le texte de tous les repos".into(), needed: false };
        self.values = general.iter().map(|_| about()).chain(values.iter().cloned()).collect();
        self.general = general;
        self.state.update(cx, |state, cx| state.set_value(text.to_string(), window, cx));
        self.read(cx);
    }

    /// Puts another text in place. The user can undo it.
    pub fn replace(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |state, cx| state.replace_all(text.to_string(), window, cx));
    }

    pub fn text(&self, cx: &App) -> String {
        self.state.read(cx).text().to_string()
    }

    pub fn verdict(&self) -> &Verdict {
        &self.verdict
    }

    /// What the text loses, in words.
    pub fn missing(&self) -> Option<String> {
        say::missing(&self.verdict, &self.values)
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let (text, c) = (self.text(cx), *cx.colors());
        self.verdict = check(&text, &self.values, self.general.as_deref());
        let style = HighlightStyle { color: Some(c.link), ..Default::default() };
        let tags = tags(&text).into_iter().map(|tag| TextDecoration::new(tag.range, style)).collect();
        self.tags.set(tags, cx);
        let wrong = self.verdict.problem.iter().map(|problem| place(&text, problem)).filter(|place| !place.is_empty());
        self.wrong.set(wrong.map(|place| RangeDecoration::new(place).with_color(c.signal)).collect(), cx);
        cx.notify();
    }

    /// Selects what is wrong.
    pub fn show_problem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(problem) = &self.verdict.problem else { return };
        let range = place(&self.text(cx), problem);
        self.state.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
            state.focus(window, cx);
        });
    }

    fn insert(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(value) = self.values.get(index) else { return };
        self.state.update(cx, |state, cx| {
            let text = say::insertion(value, &state.selected_value());
            state.replace(text, window, cx);
            state.focus(window, cx);
        });
    }

    fn value(&self, index: usize, value: &PromptValue, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let is_missing = self.verdict.missing.contains(&value.name);
        let end = if is_missing { "manque" } else { "nécessaire" };
        div()
            .id(("value", index))
            .test_support()
            .role(Role::Button)
            .aria_label(format!("Insérer {}, {}", value.name, value.about))
            .tab_index(0)
            .col()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line.opacity(0.))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.border_color(c.link))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.insert(index, window, cx)))
            .child(
                div()
                    .row()
                    .gap(px(6.))
                    .child(div().fill().truncate().type_code().text_color(c.link).child(value.name.clone()))
                    .when(value.needed, |el| {
                        let color = if is_missing { c.signal_text } else { c.text_faint };
                        el.child(div().flex_none().type_small().text_color(color).child(end))
                    }),
            )
            .child(div().type_small().text_color(c.text_faint).child(value.about.clone()))
            .into_any_element()
    }

    fn values(&self, is_below: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let values: Vec<_> = self.values.iter().enumerate().map(|(at, value)| self.value(at, value, cx)).collect();
        let title = section_title("Valeurs", "clic pour insérer", cx).px(px(9.)).pt(px(12.)).pb(px(4.));
        let all = div()
            .id("values")
            .test_support()
            .role(Role::List)
            .aria_label("Valeurs que le texte peut utiliser")
            .flex_none()
            .px(px(6.))
            .pb(px(8.))
            .border_color(c.line)
            .overflow_y_scroll()
            .child(title);
        if is_below {
            let cells = values.into_iter().map(|value| div().w(px(VALUES)).child(value));
            return all
                .w_full()
                .h(px(BELOW))
                .border_t_1()
                .child(div().flex().flex_wrap().children(cells))
                .into_any_element();
        }
        all.w(px(VALUES)).h_full().border_l_1().children(values).into_any_element()
    }
}

impl Focusable for TextEditor {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.focus_handle(cx)
    }
}

impl Render for TextEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_below = window.viewport_size().width < px(self.room);
        let text = div()
            .id("text")
            .test_support()
            .fill()
            .min_h_0()
            .when(!is_below, |el| el.h_full())
            .pt(px(8.))
            .bg(cx.colors().pane)
            .child(code_editor(&self.state, "Texte", cx).gutter_style(GutterStyle::default().with_gap(px(14.))));
        div()
            .size_full()
            .min_h_0()
            .flex()
            .when(is_below, |el| el.flex_col())
            .child(text)
            .when(!self.values.is_empty(), |el| el.child(self.values(is_below, cx)))
    }
}
