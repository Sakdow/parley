use super::{Launch, Load, objectives::Editing};
use crate::words;
use gpui_kit::accesskit::Role;
use protocol::ObjectiveTemplate;
use ui::prelude::*;

const OPTION: f32 = 51.;
/// The half of the last row says that the list goes on.
const OPTIONS: f32 = 6.5 * OPTION;

/// The mark of an objective. The user can check several.
fn mark(on: bool, cx: &App) -> Div {
    let c = *cx.colors();
    div()
        .row()
        .flex_none()
        .justify_center()
        .size(px(14.))
        .rounded(px(4.))
        .border_1()
        .border_color(if on { c.inverse } else { c.text_faint })
        .when(on, |el| el.bg(c.inverse).child(icon(Icon::Check).size(px(10.)).text_color(c.on_inverse)))
}

/// A row has one line for the detail, also if the user wrote several.
fn one_line(detail: &str) -> String {
    detail.replace('\n', " ")
}

impl Launch {
    fn option(
        &self,
        index: usize,
        option: &ObjectiveTemplate,
        has_keyboard: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if let Some(editing) = self.editing.as_ref().filter(|editing| editing.key == option.key) {
            return self.form(editing, cx).into_any_element();
        }
        let c = *cx.colors();
        let on = self.checked.contains(&option.key);
        let here = has_keyboard && self.place(cx) == index;
        let toggle = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.list.focus(window, cx);
            this.toggle(index, cx);
        });
        let row = div()
            .id(("objective", index))
            .test_support()
            .role(Role::CheckBox)
            .aria_label(words::join([option.title.clone(), option.detail.clone()]))
            .aria_toggled(on.into())
            .group("objective")
            .flex()
            .flex_none()
            .w_full()
            .h(px(OPTION))
            .gap(px(12.))
            .pl(px(7.))
            .pr(px(6.))
            .pt(px(6.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(if here { c.link } else { c.line.opacity(0.) })
            .cursor_pointer()
            .when_else(on, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover)))
            .on_click(toggle);
        if self.removing.as_ref() == Some(&option.key) {
            return row.items_center().pt_0().child(self.question(option, cx)).into_any_element();
        }
        let launched = self.was_launched(&option.title, cx).then(|| {
            div()
                .type_small()
                .text_color(c.text_faint)
                .when_else(here, |el| el.invisible(), |el| el.group_hover("objective", |s| s.invisible()))
                .child("Déjà lancé")
        });
        row.child(div().pt(px(3.)).child(mark(on, cx)))
            .child(two_lines(option.title.clone(), one_line(&option.detail), cx))
            .child(
                div()
                    .relative()
                    .row()
                    .justify_end()
                    .flex_none()
                    .h(px(37.))
                    .min_w(px(2. * size::BUTTON_SMALL))
                    .children(launched)
                    .child(self.actions(index, option.builtin, here, cx)),
            )
            .into_any_element()
    }

    fn actions(&self, index: usize, is_of_app: bool, here: bool, cx: &mut Context<Self>) -> Div {
        let edit = cx.listener(move |this, _: &ClickEvent, window, cx| this.edit(index, window, cx));
        let remove = cx.listener(move |this, _: &ClickEvent, _, cx| this.remove(index, cx));
        let (id, icon, name) = if is_of_app {
            ("hide", Icon::Hide, "Masquer cet objectif")
        } else {
            ("forget", Icon::Trash, "Retirer cet objectif")
        };
        // `hidden` with a hover crashes: the toolkit paints a child that it did not place.
        div()
            .absolute()
            .right_0()
            .row()
            .when(!here, |el| el.invisible().group_hover("objective", |s| s.visible()))
            .child(Button::icon(("edit", index), Icon::Edit, "Modifier cet objectif").small().key("F2").on_click(edit))
            .child(Button::icon((id, index), icon, name).small().key("Suppr").on_click(remove))
    }

    fn form(&self, editing: &Editing, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let save = cx.listener(|this, _: &ClickEvent, window, cx| this.save_edit(window, cx));
        let cancel = cx.listener(|this, _: &ClickEvent, window, cx| this.stop_editing(window, cx));
        let key = editing.key.clone();
        let restore = cx.listener(move |this, _: &ClickEvent, window, cx| this.forget(key.clone(), window, cx));
        let is_empty = editing.title.read(cx).value().trim().is_empty();
        div()
            .col()
            .flex_none()
            .my(px(4.))
            .mx(px(2.))
            .rounded(px(8.))
            .bg(c.pane)
            .border_1()
            .border_color(c.line_strong)
            .child(div().row().h(px(34.)).px(px(10.)).child(Field::new(&editing.title, "Objectif").bare()))
            .child(
                div()
                    .px(px(10.))
                    .py(px(7.))
                    .border_t_1()
                    .border_color(c.line)
                    .text_color(c.text_soft)
                    .child(detail_area(&editing.detail, "Détail de l’objectif")),
            )
            .child(
                div()
                    .row()
                    .gap(px(4.))
                    .p(px(4.))
                    .border_t_1()
                    .border_color(c.line)
                    .when(editing.can_restore, |el| {
                        el.child(Button::new("restore", "Revenir au texte d’origine").small().quiet().on_click(restore))
                    })
                    .child(div().flex_1())
                    .child(Button::new("edit-cancel", "Annuler").small().quiet().key("Échap").on_click(cancel))
                    .child(Button::new("edit-save", "Enregistrer").small().disabled(is_empty).on_click(save)),
            )
    }

    /// The user wrote this objective, so one click is not enough to lose it.
    fn question(&self, option: &ObjectiveTemplate, cx: &mut Context<Self>) -> Div {
        let key = option.key.clone();
        let yes = cx.listener(move |this, _: &ClickEvent, window, cx| this.forget(key.clone(), window, cx));
        let no = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.removing = None;
            cx.notify();
        });
        div()
            .row()
            .fill()
            .gap(px(6.))
            .child(two_lines("Retirer cet objectif de la liste ?", option.title.clone(), cx))
            .child(Button::new("forget-no", "Garder").small().quiet().key("Échap").on_click(no))
            .child(Button::new("forget-yes", "Retirer").small().on_click(yes))
    }

    /// The objectives that the user hid, at the end of the list.
    fn hidden(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = *cx.colors();
        let hidden = self.listed(true, cx);
        if hidden.is_empty() {
            return Vec::new();
        }
        let title = match hidden.len() {
            1 => "1 objectif masqué".to_string(),
            count => format!("{count} objectifs masqués"),
        };
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.shows_hidden = !this.shows_hidden;
            cx.notify();
        });
        let arrow = if self.shows_hidden { Icon::ChevronDown } else { Icon::ChevronRight };
        let head = Row::new("hidden")
            .flex_none()
            .text_color(c.text_faint)
            .start(icon(arrow).size(px(14.)))
            .child(title)
            .on_click(toggle);
        let rows = hidden.into_iter().enumerate().filter(|_| self.shows_hidden).map(|(index, option)| {
            let key = option.key;
            let show = cx.listener(move |this, _: &ClickEvent, _, cx| this.hide(&key, false, cx));
            div()
                .row()
                .flex_none()
                .h(px(OPTION))
                .gap(px(8.))
                .pl(px(33.))
                .pr(px(6.))
                .child(two_lines(div().text_color(c.text_soft).child(option.title), one_line(&option.detail), cx))
                .child(Button::new(("show", index), "Afficher").small().quiet().on_click(show))
                .into_any_element()
        });
        [head.into_any_element()].into_iter().chain(rows).collect()
    }

    pub(super) fn options(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let quiet = |text: &'static str| div().px(px(8.)).py(px(8.)).text_color(c.text_faint).child(text);
        match &self.load {
            Load::Started => div().h(px(OPTION)).into_any_element(),
            Load::Slow => quiet("Chargement des objectifs").h(px(OPTION)).into_any_element(),
            Load::Failed(reason) => {
                let again = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.load = Load::Started;
                    this.ask_options(cx);
                    this.lose_patience(cx);
                    cx.notify();
                });
                div()
                    .row()
                    .gap(px(8.))
                    .px(px(8.))
                    .h(px(OPTION))
                    .child(icon(Icon::Warning).text_color(c.text_faint))
                    .child(two_lines("La liste des objectifs manque. Tu peux écrire le tien.", reason.clone(), cx))
                    .child(Button::new("again", "Réessayer").small().on_click(again))
                    .into_any_element()
            }
            Load::Ready => {
                let has_keyboard = self.list.is_focused(window);
                let listed = self.listed(false, cx);
                let rows = listed.iter().enumerate();
                let rows: Vec<_> = rows.map(|(index, option)| self.option(index, option, has_keyboard, cx)).collect();
                let hidden = self.hidden(cx);
                div()
                    .id("objectives")
                    .test_support()
                    .role(Role::List)
                    .aria_label("Objectifs")
                    .track_focus(&self.list.clone().tab_stop(true))
                    .track_scroll(&self.scroll)
                    .min_h_0()
                    .max_h(px(OPTIONS))
                    .overflow_y_scroll()
                    .when(listed.is_empty(), |el| {
                        el.child(quiet("Écris un objectif, puis garde-le pour les prochaines reviews."))
                    })
                    .children(rows)
                    .children(hidden)
                    .into_any_element()
            }
        }
    }
}
