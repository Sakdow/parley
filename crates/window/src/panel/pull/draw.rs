use super::{Load, PullPanel, Version, View, info::info};
use crate::{client::Ask as _, words};
use protocol::Pull;
use ui::prelude::*;

const FILES: f32 = 204.;

impl PullPanel {
    pub(super) fn content(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(pull) = cx.replica().pulls.get(&self.pull).cloned() else {
            let detail = "Elle est fermée, ou ce n’est plus une PR que tu relis.";
            return Empty::new(Icon::Pull, "Cette PR n’est plus dans Reviews", detail).into_any_element();
        };
        let body = match self.view {
            View::Diff => self.diff_body(&pull, cx),
            View::Map => {
                let map = self.map.clone().map(AnyView::from);
                div()
                    .size_full()
                    .children(map.map(|map| map.cached(StyleRefinement::default().size_full())))
                    .into_any_element()
            }
            View::Info => info(&pull, self.talks.clone().map(AnyView::from), cx),
        };
        div()
            .id("pull")
            .track_focus(&self.focus)
            .col()
            .size_full()
            .child(self.head(&pull, cx))
            .child(div().flex_1().min_h_0().child(body))
            .child(self.send_bar(&pull, cx))
            .into_any_element()
    }

    fn head(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let this = cx.weak_entity();
        const VIEWS: [(View, &str); 3] = [(View::Diff, "Diff"), (View::Map, "Carte"), (View::Info, "Infos")];
        let current = VIEWS.iter().position(|(view, _)| *view == self.view).unwrap_or_default();
        let views = VIEWS.iter().fold(Segmented::new("pull-view", current), |all, (_, name)| all.option(*name));
        let views = views.on_pick(move |index, window, cx| {
            if let Some((view, _)) = VIEWS.get(index) {
                let _ = this.update(cx, |this, cx| this.set_view(*view, window, cx));
            }
        });
        let size =
            words::join([words::count(pull.commits as usize, "commit"), words::count(pull.files as usize, "fichier")]);
        div()
            .col()
            .flex_none()
            .gap(px(8.))
            .px(px(14.))
            .pt(px(10.))
            .pb(px(10.))
            .border_b_1()
            .border_color(c.line)
            .child(div().id("pull-title").type_title().truncate().child(pull.title.clone()))
            .child(
                div()
                    .row()
                    .gap(px(12.))
                    .h(px(size::BUTTON))
                    .child(views)
                    .child(
                        div()
                            .fill()
                            .truncate()
                            .text_color(c.text_faint)
                            .when(self.view != View::Info, |el| el.child(size)),
                    )
                    .children(match self.view {
                        View::Diff => self.progress(pull, cx).map(IntoElement::into_any_element),
                        View::Map => self.versions(cx).map(IntoElement::into_any_element),
                        View::Info => None,
                    }),
            )
    }

    fn versions(&self, cx: &App) -> Option<Segmented> {
        const VERSIONS: [(Version, &str); 3] =
            [(Version::Before, "Avant"), (Version::After, "Après"), (Version::Change, "Ce qui change")];
        let map = self.map.clone()?;
        let current = VERSIONS.iter().position(|(version, _)| *version == map.read(cx).version())?;
        let choice = VERSIONS.iter().fold(Segmented::new("map-version", current), |all, (_, name)| all.option(*name));
        Some(choice.on_pick(move |index, _, cx| {
            if let Some((version, _)) = VERSIONS.get(index) {
                map.update(cx, |map, cx| map.set_version(*version, cx));
            }
        }))
    }

    /// How many files the user read.
    fn progress(&self, pull: &Pull, cx: &App) -> Option<Div> {
        let files = self.diff.read(cx).files();
        let read = files.iter().filter(|file| pull.review.read.iter().any(|path| *path == *file.path)).count();
        let text = format!("{read} sur {} lus", files.len());
        (!files.is_empty()).then(|| div().flex_none().text_color(cx.colors().text_faint).child(text))
    }

    fn diff_body(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        match &self.load {
            Load::Started => return div().into_any_element(),
            Load::Slow => {
                return div()
                    .row()
                    .gap(px(8.))
                    .p(px(14.))
                    .text_color(c.text_faint)
                    .child(Waves::new())
                    .child("Lecture du diff")
                    .into_any_element();
            }
            Load::Failed(reason) => {
                return Empty::new(Icon::Warning, "Le diff n’est pas arrivé", reason.clone())
                    .child(
                        Button::new("load-again", "Réessayer")
                            .before(Icon::Refresh)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.load_diff(cx))),
                    )
                    .into_any_element();
            }
            Load::Ready => {}
        }
        if pull.files == 0 && self.diff.read(cx).files().is_empty() {
            let detail = "Ses commits ne changent aucun fichier par rapport à la branche cible.";
            return Empty::new(Icon::File, "Cette PR est vide", detail).into_any_element();
        }
        let cached = || StyleRefinement::default().size_full();
        div()
            .flex()
            .size_full()
            .child(
                div()
                    .w(px(FILES))
                    .min_w(px(132.))
                    .flex_shrink(1.)
                    .h_full()
                    .border_r_1()
                    .border_color(c.line)
                    .child(AnyView::from(self.files.clone()).cached(cached())),
            )
            .child(div().flex_1().min_w(px(280.)).h_full().child(AnyView::from(self.diff.clone()).cached(cached())))
            .into_any_element()
    }

    pub(super) fn general_card(&self, cx: &App) -> Div {
        let c = *cx.colors();
        div()
            .col()
            .gap(px(8.))
            .px(px(12.))
            .pt(px(10.))
            .pb(px(8.))
            .border_1()
            .border_color(c.line_strong)
            .rounded(px(size::RADIUS_CARD))
            .bg(c.raised)
            .child(
                div()
                    .row()
                    .justify_between()
                    .gap(px(8.))
                    .child(div().strong().child("Message général"))
                    .child(div().type_small().text_color(c.text_faint).child("en tête de la review")),
            )
            .child(div().id("general").test_support().child(self.general.clone()))
    }
}
