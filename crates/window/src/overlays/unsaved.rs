//! The files that only the app has, before it quits. The user saves them, loses them or stays.

use crate::{
    client::Ask as _,
    panel::code::{Drafts, Unsaved},
    shell, words,
};
use protocol::{Refusal, RefusalCode};
use ui::prelude::*;

pub struct UnsavedView {
    /// The refusal is the one of the last try.
    files: Vec<(Unsaved, Option<Refusal>)>,
    is_saving: bool,
    saving: Task<()>,
    focus: FocusHandle,
}

impl EventEmitter<DismissEvent> for UnsavedView {}

impl UnsavedView {
    pub fn new(_: &mut Window, cx: &mut App) -> Entity<Self> {
        let files = Drafts::unsaved(cx).into_iter().map(|file| (file, None)).collect();
        cx.new(|cx| Self { files, is_saving: false, saving: Task::ready(()), focus: cx.focus_handle() })
    }

    /// Quits only when no text is left. A refusal shows beside its file.
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_saving {
            return;
        }
        self.is_saving = true;
        let files: Vec<_> = self.files.iter().map(|(file, _)| file.clone()).collect();
        self.saving = cx.spawn(async move |this, cx| {
            let mut refused = Vec::new();
            for file in files {
                if let Err(refusal) = cx.update(|cx| file.save(cx)).await {
                    refused.push((file, refusal));
                }
            }
            let _ = this.update(cx, |this, cx| this.saved(&refused, cx));
        });
        cx.notify();
    }

    fn saved(&mut self, refused: &[(Unsaved, Refusal)], cx: &mut Context<Self>) {
        self.is_saving = false;
        let reason = |file: &Unsaved| {
            let same = |other: &&(Unsaved, Refusal)| other.0.repo() == file.repo() && other.0.path() == file.path();
            refused.iter().find(same).map(|(_, refusal)| refusal.clone())
        };
        let left = Drafts::unsaved(cx).into_iter().map(|file| (reason(&file), file));
        self.files = left.map(|(refusal, file)| (file, refusal)).collect();
        if self.files.is_empty() {
            shell::leave(cx);
        }
        cx.notify();
    }

    fn title(&self) -> String {
        match self.files.as_slice() {
            [(file, _)] => format!("{} n’est pas enregistré", words::file_name(file.path())),
            files => format!("{} fichiers ne sont pas enregistrés", files.len()),
        }
    }

    fn row(&self, at: usize, cx: &mut Context<Self>) -> Row {
        let c = *cx.colors();
        let (file, refusal) = &self.files[at];
        let (folder, name) = file.path().rsplit_once('/').unwrap_or(("", file.path()));
        let repo = cx.replica().repos.get(&file.repo().base()).map(|repo| repo.name.clone()).unwrap_or_default();
        let place = if folder.is_empty() { repo } else { format!("{repo}/{folder}") };
        let reason = refusal.as_ref().map(reason);
        let spoken = words::join([name.to_string(), place.clone()].into_iter().chain(reason.clone()));
        let detail = match reason {
            Some(reason) => div().text_color(c.signal_text).truncate().child(reason),
            None => div().truncate().child(place),
        };
        let show = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.files[at].0.show(window.window_handle(), cx);
            cx.emit(DismissEvent);
        });
        Row::new(("unsaved", at))
            .name(spoken)
            .py(px(5.))
            .start(icon(Icon::File).text_color(c.text_faint))
            .child(two_lines(name.to_string(), detail, cx))
            .on_click(show)
    }
}

/// The engine gives no detail for a file that changed, and the view of the file shows the two texts.
fn reason(refusal: &Refusal) -> String {
    let (advice, detail) = words::refusal(refusal);
    match refusal.code {
        RefusalCode::Changed => "A changé sur le disque, ouvre-le pour choisir".into(),
        _ if detail.is_empty() => advice.into(),
        _ => detail,
    }
}

impl Focusable for UnsavedView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for UnsavedView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let rows: Vec<_> = (0..self.files.len()).map(|at| self.row(at, cx)).collect();
        let enter = cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "enter" && this.focus.is_focused(window) {
                this.save(cx);
            }
        });
        div()
            .id("unsaved-view")
            .test_support()
            .role(accesskit::Role::AlertDialog)
            .aria_label(self.title())
            .track_focus(&self.focus)
            .on_key_down(enter)
            .floating(cx)
            .col()
            .w(px(520.))
            .child(
                div()
                    .col()
                    .gap(px(2.))
                    .px(px(16.))
                    .pt(px(14.))
                    .child(div().type_title().child(self.title()))
                    .child(div().text_color(c.text_soft).child("Sans enregistrement, ce que tu as écrit disparaît.")),
            )
            .child(
                div()
                    .id("unsaved-files")
                    .col()
                    .px(px(8.))
                    .pt(px(8.))
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                div()
                    .row()
                    .gap(px(8.))
                    .p(px(12.))
                    .child(
                        Button::new("leave", "Quitter sans enregistrer").quiet().on_click(|_, _, cx| shell::leave(cx)),
                    )
                    .child(div().fill())
                    .child(
                        Button::new("stay", "Annuler")
                            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent))),
                    )
                    .child(
                        Button::new("save-all", "Enregistrer et quitter")
                            .primary()
                            .key("Entrée")
                            .busy(self.is_saving)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save(cx))),
                    ),
            )
    }
}
