//! The first page of a pull request. Each section shows the start of its subject, and a click opens its own page.

use super::{
    Load, PullPanel, View,
    card::kind_label,
    comments::{Filter, is_draft},
    files::Pick,
    info::{body, marks, story},
    review::verdict_label,
};
use crate::{
    thread::{message_tone, verdict_proposal},
    words,
};
use protocol::{Pull, ReviewMessage, Talk};
use std::collections::HashSet;
use ui::prelude::*;

/// A pull request with more files shows the rest on the page of the files.
const FILES_SHOWN: usize = 40;
/// The comments that the section shows. "All comments" opens the others.
const COMMENTS_SHOWN: usize = 3;

impl PullPanel {
    pub(super) fn sections(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let head = lens_title("pull-title", pull.title.clone(), [story(pull, cx), marks(pull, cx)]);
        let content = lens_sections()
            .child(head)
            .children(self.waits(cx))
            .child(self.review_section(pull, cx))
            .child(self.files_section(pull, cx))
            .child(self.comments_section(cx))
            .child(body(pull, None::<Div>, cx));
        lens_scroll("pull-sections", content).into_any_element()
    }

    fn review_section(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let detail = match &pull.review.conclusion {
            Some(end) if end.reason.is_empty() => verdict_proposal(end.verdict).to_string(),
            Some(end) => format!("{}. {}", verdict_proposal(end.verdict), end.reason),
            None => "Check what leaves before the send".to_string(),
        };
        let title = format!("Verdict: {}", verdict_label(pull.review.verdict));
        let row = Row::new("pull-review")
            .name(title.clone())
            .start(icon(Icon::Goal).size(px(size::ICON_SMALL)).flex_none().text_color(cx.colors().text_faint))
            .child(two_lines(title, detail, cx))
            .end(chevron(cx))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.check(window, cx)));
        lens_section("Review", cx).child(row)
    }

    fn files_section(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let files = self.diff.read(cx).files().to_vec();
        let read: HashSet<&str> = pull.review.read.iter().map(String::as_str).collect();
        let done = files.iter().filter(|file| read.contains(file.path.as_ref())).count();
        let title = match files.len() {
            0 => "Files".to_string(),
            all => format!("Files, {done} of {all} read"),
        };
        let map = Button::new("pull-map", "Map")
            .small()
            .quiet()
            .before(Icon::Layers)
            .tip("The modules that the pull request changes")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.visit(View::Map, window, cx)));
        let section = lens_section_with(title, map, cx);
        match &self.load {
            Load::Started | Load::Slow => return section.child(faint_line("Loading the files…", cx)),
            Load::Failed(reason) => {
                let again = Button::new("load-again", "Retry")
                    .small()
                    .before(Icon::Refresh)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.load_diff(cx)));
                return section.child(faint_line(reason.clone(), cx).child(again));
            }
            Load::Ready => {}
        }
        if files.is_empty() {
            return section.child(faint_line("No file differs from the target branch.", cx));
        }
        let notes = self.file_notes(cx);
        let mut rows: Vec<AnyElement> = Vec::new();
        for (at, file) in files.iter().take(FILES_SHOWN).enumerate() {
            let path = file.path.clone();
            let open = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.visit(View::Files, window, cx);
                this.pick(&Pick(path.clone()), cx);
            });
            let line = FileLine::new(("pull-file", at), file.path.clone(), file.added, file.removed)
                .read(read.contains(file.path.as_ref()))
                .comments(notes.get(&file.path).copied().unwrap_or_default())
                .on_click(open);
            rows.push(line.into_any_element());
        }
        if files.len() > FILES_SHOWN {
            let all = Row::new("pull-all-files").child(format!("All {} files", files.len())).end(chevron(cx)).on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.tree = true;
                    this.visit(View::Files, window, cx);
                }),
            );
            rows.push(all.into_any_element());
        }
        section.child(plain_rows(rows))
    }

    fn comments_section(&self, cx: &mut Context<Self>) -> Div {
        let counts = self.counts(cx);
        let title = match counts.drafts {
            0 => "Comments".to_string(),
            drafts => format!("Comments, {}", words::count(drafts, "draft")),
        };
        if counts.all() == 0 {
            return lens_section(title, cx).child(faint_line("No comment yet.", cx));
        }
        let all = Button::new("pull-comments", format!("All {}", words::count(counts.all(), "comment")))
            .small()
            .quiet()
            .after(Icon::ChevronRight)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.filter = Filter::All;
                this.visit(View::Comments, window, cx);
            }));
        let drafts: Vec<ReviewMessage> =
            self.messages(cx).into_iter().filter(|message| is_draft(message)).cloned().collect();
        let talks: Vec<Talk> = self.talks.read(cx).all().to_vec();
        let mut rows: Vec<AnyElement> = Vec::new();
        for (at, message) in drafts.iter().take(COMMENTS_SHOWN).enumerate() {
            rows.push(self.draft_row(at, message, cx));
        }
        let mut open: Vec<&Talk> = talks.iter().filter(|talk| !talk.resolved).collect();
        open.sort_by_key(|talk| !talk.waits);
        for (at, talk) in open.into_iter().take(COMMENTS_SHOWN.saturating_sub(rows.len())).enumerate() {
            rows.extend(self.talk_row(at, talk, cx));
        }
        lens_section_with(title, all, cx).child(plain_rows(rows))
    }

    /// A draft of the review opens on its line.
    fn draft_row(&self, at: usize, message: &ReviewMessage, cx: &mut Context<Self>) -> AnyElement {
        let file = words::file_name(&message.anchor.path);
        let place = format!("{}, {file}:{}", kind_label(message.kind), message.anchor.line);
        let (path, line) = (message.anchor.path.clone(), message.anchor.line);
        Row::new(("pull-draft", at))
            .name(message.title.clone())
            .start(Dot::new(message_tone(message.kind)))
            .child(two_lines(message.title.clone(), place, cx))
            .end(chevron(cx))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.show(Some(path.clone()), Some(line), window, cx);
                this.focus_handle(cx).focus(window, cx);
            }))
            .into_any_element()
    }

    /// A discussion of the forge opens on its line, or with all the comments when it is on the pull request.
    fn talk_row(&self, at: usize, talk: &Talk, cx: &mut Context<Self>) -> Option<AnyElement> {
        let first = talk.remarks.first()?;
        let last = talk.remarks.last()?;
        let text = last.body.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().to_string();
        let place = talk.place.clone();
        let detail = match &place {
            Some(place) => format!("{}, {}:{}", first.author, words::file_name(&place.path), place.line),
            None => format!("{}, on the PR", first.author),
        };
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| match &place {
            Some(place) => {
                this.show(Some(place.path.clone()), Some(place.line), window, cx);
                this.focus_handle(cx).focus(window, cx);
            }
            None => {
                this.filter = Filter::All;
                this.visit(View::Comments, window, cx);
            }
        });
        let end = if talk.waits { Dot::new(Tone::Signal).into_any_element() } else { chevron(cx) };
        let row = Row::new(("pull-talk", at))
            .name(text.clone())
            .start(Avatar::new(last.author.clone()))
            .child(two_lines(text, detail, cx))
            .end(end)
            .on_click(open);
        Some(row.into_any_element())
    }
}

fn chevron(cx: &App) -> AnyElement {
    icon(Icon::ChevronRight)
        .size(px(size::ICON_SMALL))
        .flex_none()
        .text_color(cx.colors().text_faint)
        .into_any_element()
}
