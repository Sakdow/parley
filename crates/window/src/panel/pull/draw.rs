use super::{
    Load, NextFile, PreviousFile, PullPanel, Version, View,
    comments::{FILTERS, Filter},
    send::CONTEXT,
};
use crate::{client::Ask as _, keys::of as keys_of};
use protocol::Pull;
use ui::prelude::*;

const FILES: f32 = 248.;

impl PullPanel {
    pub(super) fn content(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(pull) = cx.replica().pulls.get(&self.pull).cloned() else {
            let detail = "Closed, or no longer yours to review.";
            return Empty::new(Icon::Pull, "PR no longer in Reviews", detail).into_any_element();
        };
        let body = match self.view {
            View::Sections => self.sections(&pull, cx),
            View::Files => self.diff_body(&pull, self.tree, cx),
            View::Comments => self.comments_body(&pull, cx),
            View::Map => {
                let map = self.map.clone().map(AnyView::from);
                div()
                    .size_full()
                    .children(map.map(|map| map.cached(StyleRefinement::default().size_full())))
                    .into_any_element()
            }
            View::Review => self.review_body(&pull, cx),
        };
        div()
            .id("pull")
            .test_support()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::send_key))
            .on_action(cx.listener(|this, _: &NextFile, window, cx| this.walk_files(false, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousFile, window, cx| this.walk_files(true, window, cx)))
            .track_focus(&self.focus)
            .col()
            .size_full()
            .children(self.head(&pull, cx))
            .child(div().flex_1().min_h_0().child(body))
            .child(self.send_bar(&pull, cx))
            .into_any_element()
    }

    /// The name of the page and its controls. The sections have none: they are the page of the pull request, and
    /// Back comes to them from the others.
    fn head(&self, pull: &Pull, cx: &mut Context<Self>) -> Option<Div> {
        let (name, controls): (&str, Vec<AnyElement>) = match self.view {
            View::Sections => return None,
            View::Files => ("Files", self.file_controls(pull, cx)),
            View::Comments => ("Comments", vec![self.filters(cx).into_any_element()]),
            View::Map => ("Map", self.versions(cx).into_iter().map(IntoElement::into_any_element).collect()),
            View::Review => ("Check before the send", Vec::new()),
        };
        let c = *cx.colors();
        let name =
            div().id("pull-page").test_support().aria_label(name).flex_none().text_color(c.text_soft).child(name);
        let head = div().row().flex_none().gap(px(12.)).h(px(44.)).px(px(14.)).border_b_1().border_color(c.line);
        Some(head.child(name).child(div().fill()).children(controls))
    }

    /// What the user read, the way to the file before and after, and the tree of the folders.
    fn file_controls(&self, pull: &Pull, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (paths, at) = self.file_place(cx);
        let this = cx.weak_entity();
        let step = move |back: bool, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.walk_files(back, window, cx));
        };
        let pager = Pager::new("pull-pager", "file", at, paths.len())
            .keys(keys_of::<PreviousFile>(cx), keys_of::<NextFile>(cx))
            .on_step(step);
        let name = if self.tree { "Hide files" } else { "Show files" };
        let toggle = Button::icon("toggle-files", Icon::Sidebar, name).small().quiet().selected(self.tree).on_click(
            cx.listener(|this, _: &ClickEvent, _, cx| {
                this.tree = !this.tree;
                cx.notify();
            }),
        );
        let mut controls: Vec<AnyElement> =
            self.progress(pull, cx).into_iter().map(IntoElement::into_any_element).collect();
        if paths.len() > 1 {
            controls.push(pager.into_any_element());
        }
        controls.push(toggle.into_any_element());
        controls
    }

    fn filters(&self, cx: &mut Context<Self>) -> Segmented {
        let counts = self.counts(cx);
        let current = FILTERS.iter().position(|(filter, _)| *filter == self.filter).unwrap_or_default();
        let choice = FILTERS.iter().fold(Segmented::new("comments-filter", current), |all, (filter, name)| {
            all.counted(*name, counts.of(*filter))
        });
        let this = cx.weak_entity();
        choice.on_pick(move |index, _, cx| {
            if let Some((filter, _)) = FILTERS.get(index) {
                let _ = this.update(cx, |this, cx| this.filter_comments(*filter, cx));
            }
        })
    }

    /// One line on what waits for the user in the comments, with the way to them.
    pub(super) fn waits(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let talks = self.talks.read(cx).all().iter().filter(|talk| talk.waits).count();
        let ready = self.ready(cx);
        let mut parts = Vec::new();
        match talks {
            0 => {}
            1 => parts.push("1 comment awaits your reply".to_string()),
            count => parts.push(format!("{count} comments await your reply")),
        }
        match ready {
            0 => {}
            1 => parts.push("1 draft to review".to_string()),
            count => parts.push(format!("{count} drafts to review")),
        }
        if parts.is_empty() {
            return None;
        }
        let see = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.filter = Filter::All;
            this.visit(View::Comments, window, cx);
        });
        let line = div()
            .id("pull-waits")
            .test_support()
            .row()
            .gap(px(10.))
            .child(Dot::new(Tone::Signal))
            .child(div().min_w_0().truncate().child(parts.join(", ")))
            .child(Button::new("see-comments", "Comments").small().quiet().on_click(see));
        Some(line.into_any_element())
    }

    fn comments_body(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        if self.counts(cx).of(self.filter) == 0 && self.filter != Filter::All {
            let (title, detail) = self.filter.nothing();
            return Empty::new(Icon::Message, title, detail).into_any_element();
        }
        self.diff_body(pull, false, cx)
    }

    fn versions(&self, cx: &App) -> Option<Segmented> {
        const VERSIONS: [(Version, &str); 3] =
            [(Version::Before, "Before"), (Version::After, "After"), (Version::Change, "Changes")];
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
        let text = format!("{read}/{} viewed", files.len());
        (!files.is_empty()).then(|| div().flex_none().text_color(cx.colors().text_faint).child(text))
    }

    /// The diff, with the tree of the files on its left when `with_files`.
    fn diff_body(&self, pull: &Pull, with_files: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        match &self.load {
            Load::Started => return gpui_kit::Empty.into_any_element(),
            Load::Slow => {
                return div()
                    .row()
                    .gap(px(8.))
                    .p(px(14.))
                    .text_color(c.text_faint)
                    .child(Waves::new())
                    .child("Loading diff…")
                    .into_any_element();
            }
            Load::Failed(reason) => {
                return Empty::new(Icon::Warning, "Diff didn’t load", reason.clone())
                    .child(
                        Button::new("load-again", "Retry")
                            .before(Icon::Refresh)
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.load_diff(cx))),
                    )
                    .into_any_element();
            }
            Load::Ready => {}
        }
        if pull.files == 0 && self.diff.read(cx).files().is_empty() {
            let detail = "No file differs from the target branch.";
            return Empty::new(Icon::File, "Empty PR", detail).into_any_element();
        }
        let cached = || StyleRefinement::default().size_full();
        let diff = AnyView::from(self.diff.clone()).cached(cached());
        if !with_files {
            return div().size_full().child(diff).into_any_element();
        }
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
            .child(div().flex_1().min_w(px(280.)).h_full().child(diff))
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
            .child(two_lines("General message", "Top of the review", cx))
            .child(div().id("general").test_support().child(self.general.clone()))
    }
}
