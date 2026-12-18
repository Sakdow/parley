use super::{FolderView, draft::Draft};
use crate::{
    client::Ask as _,
    panel::code::{Wish, waiting},
    thread::finding,
    words,
};
use protocol::{Answer, DecisionKind, FolderContext, Layer, LayerKind};
use ui::prelude::*;

/// From the strip to the text in an editor without line numbers.
const LINE_INSET: f32 = 6.;

/// A size in the same unit for all the rules, so the user can compare them.
fn kilobytes(bytes: u32) -> String {
    format!("{:.1} Ko", f64::from(bytes) / 1e3).replace('.', ",")
}

fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).chain(['.']).collect()).unwrap_or_default()
}

impl FolderView {
    /// The square of a rule and its part of the bar.
    fn tone(kind: &LayerKind, cx: &App) -> Hsla {
        let c = cx.colors();
        match kind {
            LayerKind::Personal => c.text_faint,
            LayerKind::Repo => c.text_soft,
            LayerKind::Folder | LayerKind::Pattern { .. } => c.text,
            LayerKind::Proposed => c.signal,
        }
    }

    /// The name of a rule, and when Claude reads it.
    fn layer_texts(&self, layer: &Layer, cx: &App) -> (String, String) {
        let path = layer.paths.first().map(String::as_str).unwrap_or_default();
        match &layer.kind {
            LayerKind::Personal => {
                let count = layer.paths.len();
                let name = if count > 1 { format!("Tes {count} règles perso") } else { "Ta règle perso".into() };
                (name, "À chaque message, dans tous les repos".into())
            }
            LayerKind::Repo => {
                let repo = self.repo_name(cx);
                (format!("{repo}/{path}"), format!("Dès que Claude lit un fichier de {repo}"))
            }
            LayerKind::Folder => (path.into(), "Dès que Claude lit un fichier de ce dossier".into()),
            LayerKind::Pattern { globs } => {
                (words::file_name(path).into(), format!("Pour les fichiers {}", globs.join(", ")))
            }
            LayerKind::Proposed => {
                (words::file_name(path).into(), "Proposée par Claude, pas encore enregistrée".into())
            }
        }
    }

    fn bar(context: &FolderContext, cx: &App) -> AnyElement {
        let parts = context.layers.iter().map(|layer| {
            let part = div().h_full().min_w(px(4.)).rounded(px(2.)).bg(Self::tone(&layer.kind, cx));
            part.flex_grow(layer.bytes.max(1) as f32).flex_basis(px(0.))
        });
        div().flex().flex_none().gap(px(2.)).h(px(8.)).w_full().children(parts).into_any_element()
    }

    fn layer(&self, index: usize, layer: &Layer, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let (name, help) = self.layer_texts(layer, cx);
        let path = layer.paths.first().cloned();
        let opens = matches!(layer.kind, LayerKind::Repo | LayerKind::Folder | LayerKind::Pattern { .. });
        let repo = self.key.0.clone();
        let open = cx.listener(move |_, _: &ClickEvent, _, cx| {
            if let Some(path) = path.clone() {
                cx.emit(Wish::File { repo: repo.clone(), path, at: None });
            }
        });
        let row = div()
            .id(("layer", index))
            .test_support()
            .role(accesskit::Role::ListItem)
            .aria_label(format!("{name}. {help}. {}", kilobytes(layer.bytes)))
            .row()
            .flex_none()
            .gap(px(10.))
            .min_h(px(45.))
            .mx(px(-8.))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line.opacity(0.))
            .child(div().flex_none().size(px(8.)).rounded(px(2.)).bg(Self::tone(&layer.kind, cx)))
            .child(
                div()
                    .col()
                    .fill()
                    .child(div().truncate().child(name))
                    .child(div().type_small().text_color(c.text_faint).truncate().child(help)),
            )
            .child(div().flex_none().type_small().text_color(c.text_faint).child(kilobytes(layer.bytes)));
        if !opens {
            return row.into_any_element();
        }
        row.tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.border_color(c.link))
            .on_click(open)
            .into_any_element()
    }

    fn draft(&self, index: usize, draft: &Draft, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = *cx.colors();
        let kind = &cx.replica().decisions.get(&draft.decision)?.kind;
        let folder = self.name(cx);
        let (title, place, help) = match kind {
            DecisionKind::Rule(rule) => {
                let when = if rule.folder.is_empty() {
                    "à chaque message dans ce repo".to_string()
                } else {
                    format!(
                        "seulement quand il touche un fichier de {}",
                        if rule.folder == folder { "ce dossier" } else { &rule.folder }
                    )
                };
                (
                    "Règle proposée",
                    rule.path.clone(),
                    format!("Tu peux écrire directement dedans. Claude la lit {when}."),
                )
            }
            DecisionKind::Stale(line) => {
                let place = format!("{}, ligne {}", line.path, line.line);
                let help = format!("{} Corrige la ligne verte.", sentence(&finding(&line.finding)));
                ("Une ligne est fausse", place, help)
            }
            _ => return None,
        };
        let wrong = draft.old.clone().map(|text| {
            let strip = div().flex_none().w(px(3.)).bg(c.removed);
            let text = div().fill().whitespace_normal().pl(px(LINE_INSET)).child(text);
            div().flex().min_h(px(size::CODE_LINE)).type_code().bg(c.removed_back).child(strip).child(text)
        });
        let block = div()
            .id(("draft", index))
            .test_support()
            .flex_none()
            .py(px(10.))
            .rounded(px(8.))
            .border_1()
            .border_color(c.line_strong)
            .overflow_hidden()
            .children(wrong)
            .child(
                div().h(draft.height(cx)).mx(px(-4.)).child(code_editor(&draft.editor, title, cx).disabled(draft.sent)),
            );
        let save = {
            let decision = draft.decision.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                let Some(draft) = this.drafts.iter().find(|draft| draft.decision == decision) else { return };
                let answer = Answer::SaveRule { text: draft.text(cx) };
                this.answer(decision.clone(), answer, cx);
            })
        };
        let refuse = {
            let decision = draft.decision.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| this.answer(decision.clone(), Answer::Dismiss, cx))
        };
        let can_save = draft.can_save(cx);
        let first = |id: &'static str, label: &'static str| {
            let button = Button::new(id, label).disabled(!can_save);
            if index == 0 { button.primary() } else { button }
        };
        let actions = div().row().flex_none().flex_wrap().gap(px(8.));
        let actions = if draft.old.is_some() {
            actions
                .child(first("fix-line", "Corriger la ligne").on_click(save))
                .child(Button::new("keep-line", "La garder").quiet().disabled(draft.sent).on_click(refuse))
        } else {
            actions
                .child(first("save-rule", "Ajouter la règle").on_click(save))
                .child(Button::new("refuse-rule", "Refuser").quiet().disabled(draft.sent).on_click(refuse))
        };
        let head = div()
            .row()
            .flex_none()
            .gap(px(8.))
            .child(div().flex_none().strong().child(title))
            .child(div().min_w_0().truncate().type_code().text_color(c.text_faint).child(place));
        let part = div().col().flex_none().pt(px(26.)).child(head.pb(px(8.))).child(block);
        let help = div().pt(px(8.)).pb(px(12.)).text_color(c.text_faint).child(help);
        Some(part.child(help).child(actions).into_any_element())
    }

    /// The end of the page, when Claude proposes nothing here.
    fn add(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let part = div().col().flex_none().items_start().pt(px(22.)).gap(px(12.));
        if self.asked {
            let text = div().row().gap(px(8.)).text_color(c.text_soft).child(Dot::new(Tone::Good));
            return part.child(text.child("Claude a ta demande. Sa règle arrivera ici.")).into_any_element();
        }
        let has_thread = self.scope.thread.is_some();
        let text = match (self.has_own_rule(), has_thread) {
            (false, true) => "Ce dossier n’a pas de règle à lui. Claude peut lire le code et t’en proposer une.",
            (false, false) => "Ce dossier n’a pas de règle à lui.",
            (true, true) => "Claude peut lire le code et proposer une autre règle.",
            (true, false) => "Tu peux ajouter une règle pour ce dossier.",
        };
        let ask = cx.listener(|this, _: &ClickEvent, _, cx| this.ask_claude(cx));
        let write = cx.listener(|this, _: &ClickEvent, _, cx| this.write_rule(cx));
        let write = Button::new("write-rule", "Écrire une règle").on_click(write);
        let actions = div()
            .row()
            .gap(px(8.))
            .when(has_thread, |el| el.child(Button::new("ask-rule", "Proposer une règle").on_click(ask)))
            .child(if has_thread { write.quiet() } else { write });
        part.child(div().text_color(c.text_soft).child(text)).child(actions).into_any_element()
    }
}

impl Render for FolderView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.folder").entered();
        let c = *cx.colors();
        let root = div().id("folder").track_focus(&self.focus).size_full();
        let Some(context) = &self.context else {
            let content = match &self.refusal {
                Some(refusal) => {
                    let (title, detail) = words::refusal(refusal);
                    let again = cx.listener(|this, _: &ClickEvent, window, cx| this.load(window, cx));
                    let again = Button::new("again", "Réessayer").on_click(again);
                    Empty::new(Icon::Warning, title, detail).child(again).into_any_element()
                }
                None => {
                    let text = div().p(px(16.)).text_color(c.text_faint).child("Lecture des règles");
                    waiting("folder-wait", text, cx)
                }
            };
            return root.child(content);
        };
        let total = kilobytes(context.layers.iter().map(|layer| layer.bytes).sum());
        let title = div()
            .flex()
            .flex_none()
            .items_baseline()
            .gap(px(5.))
            .type_title()
            .child(div().flex_none().child("Ce que Claude lit dans"))
            .child(div().min_w_0().truncate().type_code().type_title().child(self.name(cx)));
        let about = div().flex_none().type_small().text_color(c.text_faint).pt(px(3.));
        let about = about.child(format!("{total} au total, dans cet ordre"));
        let layers: Vec<_> =
            context.layers.iter().enumerate().map(|(index, layer)| self.layer(index, layer, cx)).collect();
        let drafts: Vec<_> =
            self.drafts.iter().enumerate().filter_map(|(index, draft)| self.draft(index, draft, cx)).collect();
        // The height of a text needs its width, which the first frame gives.
        if self.drafts.iter().any(|draft| draft.editor.read(cx).text_bounds().is_none()) {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        let has_drafts = !drafts.is_empty();
        root.overflow_y_scroll()
            .col()
            .pt(px(16.))
            .px(px(20.))
            .pb(px(24.))
            .child(title)
            .child(about)
            .child(
                div()
                    .col()
                    .flex_none()
                    .pt(px(14.))
                    .child(Self::bar(context, cx))
                    .child(div().pt(px(5.)).children(layers)),
            )
            .children(drafts)
            .when(!has_drafts, |el| el.child(self.add(cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_the_sizes_have_one_unit() {
        assert_eq!(kilobytes(400), "0,4 Ko");
        assert_eq!(kilobytes(10_300), "10,3 Ko");
    }
}
