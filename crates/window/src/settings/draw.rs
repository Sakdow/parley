use super::{
    Part, SettingsPage,
    fields::Slot,
    row::{Line, chip},
};
use crate::{
    client::Ask as _,
    go::{self, Target},
    setup,
    texts::Texts,
    words,
};
use gpui_kit::TestSupportExt as _;
use ui::prelude::*;

const WIDTH: f32 = 680.;
/// The names of the parts need this width on the left.
const INDEX: f32 = 150.;
const INDEX_FROM: f32 = 1_300.;

/// The way back to the setup page, with what is not ready.
fn setup_line(cx: &App) -> impl IntoElement {
    let replica = cx.replica();
    let detail = match setup::not_ready(replica) {
        0 => "Tout est prêt.".to_string(),
        count => format!("{} à régler.", words::count(count, "point")),
    };
    let open = Button::new("open-setup", "Ouvrir").on_click(go::go(Target::Setup));
    div().pt(px(16.)).child(Line::new("Mise en route", detail).control(open))
}

impl SettingsPage {
    fn part(&self, at: usize, cx: &mut Context<Self>) -> Div {
        let (part, title) = Part::ALL[at];
        let rows = match part {
            Part::Notify => self.notify(cx),
            Part::Reviews => self.reviews(cx),
            Part::Claude => self.claude(cx),
            Part::Places => self.places(cx),
            Part::Look => self.look(cx),
            Part::Keys => super::keys::rows(cx),
            Part::Faults => self.faults(cx),
            Part::Engine => self.engine(cx),
            Part::Memory => self.memory(cx),
            Part::About => self.about(cx),
        };
        div().w_full().px(px(40.)).row().items_start().justify_center().child(
            div()
                .col()
                .w_full()
                .max_w(px(WIDTH))
                .when(at == 0, |el| el.pt(px(28.)).child(div().type_page().child("Réglages")).child(setup_line(cx)))
                .pb(px(if at + 1 == Part::ALL.len() { 48. } else { 0. }))
                .child(div().strong().pt(px(25.)).pb(px(7.)).child(title))
                .children(rows),
        )
    }

    /// The list of the parts in the empty space on the left.
    fn index(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let texts = (None, "Textes envoyés à Claude");
        let parts = Part::ALL.iter().map(|(part, name)| (Some(*part), *name)).chain([texts]);
        let names = parts.enumerate().map(|(at, (part, name))| {
            let on = at == self.current;
            div()
                .id(("part", at))
                .test_support()
                .role(accesskit::Role::Link)
                .aria_label(name)
                .aria_selected(on)
                .tab_index(0)
                .row()
                .h(px(size::TREE_ROW))
                .px(px(8.))
                .rounded(px(size::RADIUS))
                .border_1()
                .border_color(c.line.opacity(0.))
                .focus_visible(move |s| s.border_color(c.link))
                .cursor_pointer()
                .text_color(if on { c.text } else { c.text_faint })
                .hover(move |s| s.text_color(c.text))
                .child(name)
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| match part {
                    Some(part) => this.go_to(part, cx),
                    None => this.open_texts(window, cx),
                }))
        });
        // The right edge follows the left edge of the column in the center.
        div()
            .absolute()
            .top(px(74.))
            .left_0()
            .w(relative(0.5))
            .flex()
            .justify_end()
            .pr(px(WIDTH / 2. + 24.))
            .child(div().col().w(px(INDEX)).type_small().children(names))
    }

    fn texts(&self, texts: &Entity<Texts>, cx: &mut Context<Self>) -> Div {
        let back = cx.listener(|this, _: &ClickEvent, window, cx| this.close_texts(window, cx));
        let head = div()
            .row()
            .flex_none()
            .h(px(size::NAV_ROW + 12.))
            .px(px(8.))
            .gap(px(4.))
            .border_b_1()
            .border_color(cx.colors().line)
            .child(Button::icon("texts-back", Icon::ChevronLeft, "Revenir aux réglages").on_click(back))
            .child(div().strong().child("Textes envoyés à Claude"));
        div().col().size_full().child(head).child(div().fill().min_h_0().child(texts.clone()))
    }

    /// A list of words with a field to add one.
    pub(super) fn words(&self, slot: Slot, words: &[String], cx: &mut Context<Self>) -> Div {
        let id = slot.name();
        div()
            .row()
            .flex_wrap()
            .gap(px(6.))
            .children(words.iter().enumerate().map(|(at, word)| {
                let gone = word.clone();
                let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.change(
                        |settings| {
                            if let Some(words) = slot.words(settings) {
                                words.retain(|word| *word != gone);
                            }
                        },
                        cx,
                    );
                });
                chip((id, at), word.clone(), remove, cx)
            }))
            .child(div().w(px(260.)).child(Field::new(self.fields.get(slot), id)))
    }

    pub(super) fn wrong(&self, slot: Slot) -> Option<&'static str> {
        self.problem.filter(|(wrong, _)| *wrong == slot).map(|(_, text)| text)
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.settings").entered();
        self.drawn = std::time::Instant::now();
        if let Some(texts) = self.texts.clone().filter(|_| self.in_texts) {
            return self.texts(&texts, cx).into_any_element();
        }
        let this = cx.entity();
        let parts =
            list(self.list.clone(), move |at, _, cx| this.update(cx, |this, cx| this.part(at, cx)).into_any_element());
        div()
            .id("settings")
            .role(accesskit::Role::Main)
            .aria_label("Réglages")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::pressed))
            .relative()
            .size_full()
            .overflow_hidden()
            .child(parts.size_full())
            .when(window.viewport_size().width >= px(INDEX_FROM), |el| el.child(self.index(cx)))
            .into_any_element()
    }
}
