//! The tab on the screen over the bar of the review.

use super::{Load, NextFile, PreviousFile, PullPanel, View, send::CONTEXT};
use crate::{client::Ask as _, keys::of as keys_of};
use protocol::{Command, Pull};
use ui::prelude::*;

impl PullPanel {
    pub(super) fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(pull) = self.shown(cx).cloned() else {
            let detail = "Closed, or no longer yours to review.";
            return board_nothing("PR no longer in Reviews", detail, None::<Button>, cx).into_any_element();
        };
        let bar = self.bar(&pull, cx);
        let page = match self.view {
            View::Pull => over_bar(self.about(&pull, cx), bar),
            View::Read => over_bar(self.read_body(&pull, cx), bar),
            View::Comments => over_bar(self.comments_body(cx), bar),
            View::Send => over_bar(self.check_body(&pull, window, cx), bar),
            View::Files => self.files_body(&pull, bar, cx),
            View::Map => behind_bar(self.map_body(bar.is_some(), cx), bar.map(RoundBar::over)),
        };
        // The page of the pull request draws the tabs under its title.
        let tabs = self.host.is_some().then(|| self.tabs(true, false, cx)).flatten();
        div()
            .id("pull")
            .test_support()
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::send_key))
            .on_action(cx.listener(|this, _: &NextFile, window, cx| this.walk_files(false, window, cx)))
            .on_action(cx.listener(|this, _: &PreviousFile, window, cx| this.walk_files(true, window, cx)))
            .on_action(cx.listener(Self::close))
            .on_key_down(cx.listener(Self::key_down))
            .track_focus(&self.focus)
            .col()
            .size_full()
            .children(tabs)
            .children(self.late(cx))
            .child(page.fill().min_h_0())
            .into_any_element()
    }

    /// The files or the map of the last commit did not come, so the older ones stay under this line.
    fn late(&self, cx: &mut Context<Self>) -> Option<Banner> {
        let (text, why) = match self.view {
            View::Files => ("These files are from an older commit", self.late.clone()?),
            View::Map => ("This map is from an older commit", self.map.as_ref()?.read(cx).late()?.clone()),
            _ => return None,
        };
        let again = cx.listener(|this, _: &ClickEvent, _, cx| match &this.map {
            Some(map) if this.view == View::Map => map.update(cx, |map, cx| map.ask(cx)),
            _ => this.load_diff(cx),
        });
        let mark = icon(Icon::Warning).size(px(size::ICON_SMALL)).text_color(cx.colors().removed);
        let line = Banner::new("pull-late", text).name(text).mark(mark).detail(why);
        Some(line.child(Button::new("late-again", "Retry").small().on_click(again)))
    }

    fn map_body(&self, has_bar: bool, cx: &mut Context<Self>) -> AnyElement {
        let Some(map) = self.map.clone() else { return gpui_kit::Empty.into_any_element() };
        map.update(cx, |map, cx| map.set_bar(has_bar, cx));
        AnyView::from(map).cached(StyleRefinement::default().size_full()).into_any_element()
    }

    /// The open file, with the tree of the others on its left.
    fn files_body(&self, pull: &Pull, bar: Option<RoundBar>, cx: &mut Context<Self>) -> Div {
        match &self.load {
            Load::Started => return over_bar(gpui_kit::Empty, bar),
            Load::Slow => return over_bar(loads("Loading the files…", cx), bar),
            Load::Failed(reason) => {
                let again = Button::new("load-again", "Retry")
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.load_diff(cx)));
                return over_bar(board_nothing("The files did not load", reason.clone(), Some(again), cx), bar);
            }
            Load::Ready => {}
        }
        if self.diff.read(cx).files().is_empty() {
            let detail = "No file differs from the target branch.";
            return over_bar(board_nothing("Empty PR", detail, None::<Button>, cx), bar);
        }
        let cached = || StyleRefinement::default().size_full();
        let tree = self.has_tree().then(|| AnyView::from(self.files.clone()).cached(cached()));
        let diff = AnyView::from(self.diff.clone()).cached(cached());
        files_page(tree, self.file_head(pull, cx), over_bar(diff, bar), cx)
    }

    /// The name of the open file, and the way to the others.
    fn file_head(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let (paths, at) = self.file_place(cx);
        let open = at.and_then(|at| self.diff.read(cx).files().get(at).cloned());
        let path = open.as_ref().map(|file| file.path.clone()).unwrap_or_default();
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
        let has_tree = self.has_tree();
        let tree = Button::icon("toggle-files", Icon::Rows, if has_tree { "Hide the files" } else { "Show the files" })
            .quiet()
            .selected(has_tree)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.tree = Some(!has_tree);
                cx.notify();
            }));
        let head = FileHead {
            name: name.to_string().into(),
            folder: folder.to_string().into(),
            added: open.as_ref().map_or(0, |file| file.added),
            removed: open.as_ref().map_or(0, |file| file.removed),
        };
        let mut actions: Vec<AnyElement> = Vec::new();
        if let Some(repo) = pull.repo.clone() {
            let target = crate::go::Target::File { repo, path: path.to_string(), line: None };
            let whole = Button::new("whole-file", "Whole file").quiet().on_click(crate::go::go(target));
            actions.push(whole.into_any_element());
        }
        let is_read = pull.review.read.iter().any(|read| **read == *path);
        let seen = Button::new("mark-viewed", if is_read { "Viewed" } else { "Mark viewed" })
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.view_file(!is_read, window, cx)));
        let seen = if is_read { seen.before(Icon::Check) } else { seen };
        actions.push(seen.into_any_element());
        if paths.len() > 1 {
            let this = cx.weak_entity();
            let step = move |back: bool, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.walk_files(back, window, cx));
            };
            let pager = Pager::new("pull-pager", "file", at, paths.len())
                .plain()
                .keys(keys_of::<PreviousFile>(cx), keys_of::<NextFile>(cx))
                .on_step(step);
            actions.push(pager.into_any_element());
        }
        head.draw(tree, actions, cx)
    }

    /// A file that the user read leads to the next one.
    fn view_file(&mut self, read: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (paths, Some(at)) = self.file_place(cx) else { return };
        cx.command(Command::MarkRead { pull: self.pull.clone(), path: paths[at].to_string(), read });
        if read && at + 1 < paths.len() {
            self.walk_files(false, window, cx);
        }
    }
}
