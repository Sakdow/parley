use super::{Piece, ThreadView, ci};
use crate::{
    client::Ask as _,
    go::{self, Target},
    team, words,
};
use gpui_kit::component::text::TextViewState;
use protocol::*;
use ui::prelude::*;

/// A message of the user can be a long log. The rest shows after a click.
const LINES: usize = 14;
/// The height of a line of a message.
const MESSAGE_LINE: f32 = 24.;
/// A message of the user stays on the right, narrower than the text of Claude.
const BUBBLE: f32 = 0.8;
const BUBBLE_RADIUS: f32 = 16.;

impl ThreadView {
    pub(super) fn piece(&mut self, index: usize, piece: &Piece, cx: &mut Context<Self>) -> AnyElement {
        match piece {
            Piece::Branched => self.branched(cx),
            Piece::You { turn, .. } => self.you(index, *turn, cx),
            Piece::Event { turn } => self.event(*turn, cx),
            Piece::Work { turn, from, until, running } => self.work(index, *turn, *from..*until + 1, *running, cx),
            Piece::Think { turn, step } => self.think(*turn, *step, cx),
            Piece::Say { turn, step } => self.text(*turn, *step, cx),
            Piece::Raw { turn, step } => self.raw(index, *turn, *step, cx),
            Piece::Tool { turn, step } => self.tool(index, *turn, *step, cx),
            Piece::Plan { turn, step, .. } => self.proposed_plan(*turn, *step, cx),
            Piece::Live { .. } => self.live_text(cx),
            Piece::Ended { turn } => self.ended(*turn, cx),
            Piece::Report { turn, .. } => self.report(*turn, cx),
            Piece::Changes { turn } => self.changes(*turn, cx),
            Piece::Delivery { id, .. } => self.delivery(id, cx),
            Piece::Checks { pull } => self.checks_card(pull, cx),
            Piece::Joined { pull, .. } => self.joined(index, pull, cx),
            Piece::Point { turn, step } => self.point(*turn, *step, cx),
            Piece::Team { turn } => self.team_row(*turn, cx),
        }
    }

    pub(super) fn turn<'a>(&self, index: u32, cx: &'a App) -> Option<&'a Turn> {
        cx.replica().open.get(&self.id)?.turns.get(&index)
    }

    pub(super) fn step<'a>(&self, turn: u32, step: u32, cx: &'a App) -> Option<&'a Step> {
        let open = cx.replica().open.get(&self.id)?;
        open.steps.get(&open.turns.get(&turn)?.id)?.get(&step)
    }

    /// `Post to Bench`, or `Post to all agents`.
    fn post_caption(&self, post: &PostId, cx: &App) -> String {
        let open = cx.replica().open.get(&self.id);
        let to = open.and_then(|open| Some((open, open.posts.get(post)?.to.as_ref()?)));
        match to {
            Some((open, member)) => format!("Post to {}", team::name_of(member, &team::of(open))),
            None => "Post to all agents".into(),
        }
    }

    fn you(&mut self, index: usize, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx).cloned() else { return div().into_any_element() };
        if let Some(editor) = self.edit_box(at, cx) {
            return editor;
        }
        let c = *cx.colors();
        let caption = match &turn.origin {
            Origin::Review { .. } => Some((Icon::Goal, String::from("Review started"))),
            Origin::Fix { .. } => Some((Icon::Edit, "Review message fix".into())),
            Origin::Fresh { .. } => Some((Icon::Refresh, "Fresh start with a summary".into())),
            Origin::Post { post } => Some((Icon::Team, self.post_caption(post, cx))),
            Origin::Fault { .. } => Some((Icon::Bug, "App error to investigate".into())),
            Origin::Cure { .. } => Some((Icon::Bug, "App error fix".into())),
            Origin::Remote => Some((Icon::Phone, "From the Claude app".into())),
            _ if turn.state == TurnState::Queued && turn.sent => {
                Some((Icon::Clock, "Claude reads it at the next step".into()))
            }
            _ => None,
        };
        let long = turn.text.lines().count() > LINES || turn.text.len() > 1_600;
        let opened = self.opened.contains(&(at, u32::MAX));
        let more = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle((at, u32::MAX), index, cx));
        let menu = self.menu_button(at, cx);
        let actions = self.you_actions(at, turn.text.clone(), menu, c);
        let right_click = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            this.open_menu(at, Some(event.position), window, cx);
        });
        let text = self.sent.take(turn.id.clone(), at, || {
            let markdown = words::literal(&turn.text);
            cx.new(|cx| TextViewState::markdown(&markdown, cx))
        });
        self.watch_drawn(super::find::Place::You(turn.id.clone()), &text, cx);
        let message = div()
            .id(("you", at as usize))
            .test_support()
            .group("you")
            .relative()
            .on_mouse_down(MouseButton::Right, right_click)
            .col()
            .self_end()
            .max_w(relative(BUBBLE))
            .gap(px(6.))
            .bg(c.raised)
            .rounded(px(BUBBLE_RADIUS))
            .px(px(16.))
            .py(px(10.))
            .when(turn.state == TurnState::Queued, |el| el.opacity(0.7))
            .children(caption.map(|(glyph, text)| {
                div()
                    .row()
                    .gap(px(6.))
                    .type_small()
                    .text_color(c.text_faint)
                    .child(icon(glyph).size(px(size::ICON_SMALL)))
                    .child(text)
            }))
            .child(
                div()
                    .type_message()
                    .when(long && !opened, |el| el.max_h(px(MESSAGE_LINE * LINES as f32)).overflow_hidden())
                    .child(prose(&text, cx)),
            )
            .when(long, |el| {
                let label = if opened { "Collapse" } else { "Show all" };
                el.child(div().flex().child(Button::new(("more", at as usize), label).small().quiet().on_click(more)))
            })
            .when(!turn.attachments.is_empty(), |el| {
                el.child(
                    div().row().flex_wrap().gap(px(6.)).children(
                        turn.attachments
                            .iter()
                            .enumerate()
                            .map(|(index, attachment)| super::composer::chip(("sent", index), attachment, None, cx)),
                    ),
                )
            })
            .child(actions)
            .children(self.menu_at(at, cx));
        div().col().child(message).children(self.resume_card(at, cx)).into_any_element()
    }

    /// The buttons of a message of the user, over its top right corner. They show under the mouse, and stay while its
    /// menu is open.
    fn you_actions(&self, at: u32, text: String, menu: AnyElement, c: ui::Palette) -> AnyElement {
        let held = self.menu == Some((at, None));
        div()
            .absolute()
            .top(px(5.))
            .right(px(5.))
            .row()
            .gap(px(2.))
            .p(px(1.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.line)
            .bg(c.pane)
            .when(!held, |el| el.invisible().group_hover("you", |s| s.visible()))
            .child(CopyButton::new(SharedString::from(format!("copy-{at}-{}", u32::MAX)), text, "Copy"))
            .child(menu)
            .into_any_element()
    }

    fn event(&self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx) else { return div().into_any_element() };
        if let Origin::Restored { checkpoint, block: Some(block), .. } = &turn.origin {
            return self.block_note(at, checkpoint.clone(), block.clone(), cx);
        }
        let number = |pull: &PullId| cx.replica().pulls.get(pull).map_or(0, |pull| pull.number);
        let (glyph, text) = match &turn.origin {
            Origin::Joined { pull } => (Icon::Pull, format!("Review of PR #{} joined, then detached", number(pull))),
            Origin::Detached { pull } => (Icon::Pull, format!("Review of PR #{} detached", number(pull))),
            Origin::Restored { files, .. } => {
                (Icon::Restore, format!("{} restored", words::count(*files as usize, "file")))
            }
            Origin::Background => (Icon::Clock, "Background task done. Claude resumes.".into()),
            _ => (Icon::Clock, String::new()),
        };
        quiet_line(glyph, text, cx).into_any_element()
    }

    /// A block that the user took out of its file, or put back. The last note on a block can undo it.
    fn block_note(
        &self,
        at: u32,
        checkpoint: CheckpointId,
        block: RevertedBlock,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let same = |turn: &Turn| {
            matches!(&turn.origin, Origin::Restored { checkpoint: of, block: Some(other), .. }
                if *of == checkpoint && other.repo == block.repo && other.path == block.path && other.line == block.line)
        };
        let open = cx.replica().open.get(&self.id);
        let last = open.and_then(|open| open.turns.iter().rev().find(|(_, turn)| same(turn)).map(|(at, _)| *at));
        let name = words::file_name(&block.path);
        let text = match block.back {
            true => format!("Block put back in {name}, line {}", block.line),
            false => format!("Block reverted in {name}, line {}", block.line),
        };
        let line = quiet_line(Icon::Restore, text, cx).min_h(px(size::BUTTON_SMALL));
        if block.back || last != Some(at) {
            return line.into_any_element();
        }
        let back = Command::RevertBlock { checkpoint, block: RevertedBlock { back: true, ..block }, old_path: None };
        let button = Button::new(("back", at as usize), "Reapply").small().quiet();
        line.child(button.on_click(move |_, _, cx| cx.command(back.clone()))).into_any_element()
    }

    fn text(&mut self, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(Step { id, body: StepBody::Say { text, .. }, .. }) = self.step(at, step, cx).cloned() else {
            return div().into_any_element();
        };
        let state = self.prose.take(id.clone(), at, || cx.new(|cx| TextViewState::markdown(&text, cx)));
        self.watch_drawn(super::find::Place::Say(id), &state, cx);
        let c = *cx.colors();
        div()
            .id(SharedString::from(format!("say-{at}-{step}")))
            .test_support()
            .group("say")
            .relative()
            .type_message()
            .child(prose(&state, cx))
            .child(
                div()
                    .id(SharedString::from(format!("copy-over-{at}-{step}")))
                    .test_support()
                    .absolute()
                    .top(px(-20.))
                    .right(px(0.))
                    .rounded(px(size::RADIUS_SMALL))
                    .border_1()
                    .border_color(c.line)
                    .bg(c.pane)
                    // It stands above the text, out of its box: the mouse on its way to it leaves the text.
                    .opacity(0.)
                    .hover(|s| s.opacity(1.))
                    .group_hover("say", |s| s.opacity(1.))
                    .child(CopyButton::new(SharedString::from(format!("copy-{at}-{step}")), text, "Copy")),
            )
            .into_any_element()
    }

    fn live_text(&mut self, cx: &mut Context<Self>) -> AnyElement {
        match &self.live {
            Some((_, state)) => div().type_message().child(prose(state, cx)).into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn think(&self, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(Step { body: StepBody::Think { text, .. }, .. }) = self.step(at, step, cx) else {
            return div().into_any_element();
        };
        let c = *cx.colors();
        div()
            .border_l_2()
            .border_color(c.line_strong)
            .pl(px(12.))
            .text_color(c.text_faint)
            .child(text.clone())
            .into_any_element()
    }

    /// A message that this version of the app does not know. It shows as it is.
    fn raw(&mut self, index: usize, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(Step { id, body: StepBody::Raw { kind, json }, .. }) = self.step(at, step, cx).cloned() else {
            return div().into_any_element();
        };
        let c = *cx.colors();
        let opened = self.opened.contains(&(at, step));
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle((at, step), index, cx));
        let text = opened.then(|| serde_json::to_string_pretty(&json).unwrap_or_default());
        div()
            .col()
            .gap(px(4.))
            .child(
                Row::new(("raw", step as usize))
                    .start(icon(Icon::Message).text_color(c.text_faint))
                    .child(div().text_color(c.text_soft).child(format!("Unknown Claude Code message: {kind}")))
                    .on_click(toggle),
            )
            .children(text.map(|text| self.output(index, id, text, cx)))
            .into_any_element()
    }

    fn ended(&mut self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx).cloned() else { return div().into_any_element() };
        if let Some(TurnFailure::NotSent(refusal)) = &turn.failure
            && let Some(card) = self.moved_card(at, refusal, cx)
        {
            return card;
        }
        let c = *cx.colors();
        match &turn.state {
            TurnState::Failed { reason } => {
                let (title, detail) = match &turn.failure {
                    Some(TurnFailure::NotSent(refusal)) => ("Message not sent", words::refusal_line(refusal)),
                    _ => ("Turn failed", reason.clone()),
                };
                div()
                    .row()
                    .items_start()
                    .gap(px(8.))
                    .p(px(10.))
                    .card(cx)
                    .child(icon(Icon::Warning).mt(px(2.)).text_color(c.removed))
                    .child(two_lines(title, detail, cx))
                    .into_any_element()
            }
            TurnState::Interrupted => quiet_line(Icon::Pause, "Interrupted".into(), cx).into_any_element(),
            _ => quiet_line(Icon::Stop, "Stopped by you".into(), cx).into_any_element(),
        }
    }

    fn report(&mut self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx).cloned() else { return div().into_any_element() };
        let c = *cx.colors();
        let repo = self.thread(cx).and_then(|thread| thread.repos().next()).cloned();
        let (added, removed) = turn.changed.iter().fold((0, 0), |sum, file| (sum.0 + file.added, sum.1 + file.removed));
        let mut items = turn.report.clone();
        if items.is_empty() {
            items.push(ReportItem {
                kind: ReportKind::Done,
                title: "Files changed".into(),
                detail: String::new(),
                ask: None,
                files: turn.changed.iter().map(|file| file.path.clone()).collect(),
                found: false,
                settled: false,
            });
        }
        // The line of the files under the report gives their size.
        let card =
            cx.replica().open.get(&self.id).and_then(|open| open.changes_turn()).map(|turn| turn.index) == Some(at);
        let rows = items.into_iter().enumerate().map(|(index, item)| {
            let shows_files = item.kind != ReportKind::NotDone && !item.files.is_empty() && repo.is_some();
            let detail = if shows_files && index == 0 && !turn.changed.is_empty() && !card {
                words::size_of(turn.changed.len(), added, removed)
            } else {
                item.detail.clone()
            };
            let (glyph, color) = match item.kind {
                ReportKind::Done => (Icon::Check, c.added),
                ReportKind::NotDone if item.settled => (Icon::Check, c.text_faint),
                ReportKind::NotDone => (Icon::Warning, c.signal),
                ReportKind::Unasked => (Icon::Plus, c.text_faint),
            };
            let title = match item.kind {
                ReportKind::Unasked if item.found => {
                    let names = item.files.iter().map(|path| words::file_name(path).to_string());
                    format!("Changed but not in the report: {}", words::join(names))
                }
                ReportKind::Unasked => format!("Beyond your request: {}", item.title),
                _ => item.title.clone(),
            };
            let row = Row::new(("report", at as usize * 100 + index))
                .name(title.clone())
                .px(px(0.))
                .py(px(5.))
                .gap(px(10.))
                .items_start()
                .start(icon(glyph).mt(px(2.)).text_color(color))
                .child(div().col().fill().child(title).when(!detail.is_empty(), |el| {
                    el.child(div().type_small().text_color(c.text_faint).line_clamp(3).child(detail))
                }));
            match (item.ask, &repo) {
                (Some(ask), _) if !item.settled => {
                    let turn = turn.id.clone();
                    let run = cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.command(Command::SettleReport { turn: turn.clone(), item: index as u32 });
                        this.say(ask.clone(), Vec::new(), SendWhen::Now, cx);
                    });
                    row.end(Button::new(("ask", index), "Do it").small().on_click(run))
                }
                (_, Some(repo)) if shows_files => {
                    let target = Target::Changes { repo: repo.clone(), path: item.files.first().cloned(), turn: false };
                    row.end(icon(Icon::ChevronRight).text_color(c.text_faint)).on_click(go::go(target))
                }
                _ => row,
            }
        });
        plain_rows(rows).into_any_element()
    }

    fn delivery(&mut self, id: &DeliveryId, cx: &mut Context<Self>) -> AnyElement {
        let replica = cx.replica();
        let Some(delivery) = replica.open.get(&self.id).and_then(|open| open.deliveries.get(id)) else {
            return div().into_any_element();
        };
        let c = *cx.colors();
        let carded: Vec<&RepoId> = ci::opened(delivery, replica).map(|(repo, _)| repo).collect();
        // The card of the pull request shows each check, so the line that follows them goes.
        let followed = |step: &&DeliveryStep| step.kind != DeliveryKind::Follow || !carded.contains(&&step.repo);
        let rows = delivery.steps.iter().filter(followed).enumerate().map(|(index, step)| {
            let (title, detail) = words::step(step, replica);
            let start = match &step.state {
                DeliveryState::Waiting => Dot::new(Tone::Faint).hollow().into_any_element(),
                DeliveryState::Running => Waves::new().into_any_element(),
                DeliveryState::Done => icon(Icon::Check).text_color(c.added).into_any_element(),
                DeliveryState::Failed { .. } => icon(Icon::Warning).text_color(c.removed).into_any_element(),
            };
            Row::new(("delivery", index))
                .rounded(px(0.))
                .px(px(12.))
                .gap(px(10.))
                .start(div().w(px(size::ICON)).flex().justify_center().child(start))
                .child(div().fill().truncate().child(title))
                .end(div().max_w(px(320.)).truncate().type_small().text_color(c.text_faint).child(detail))
        });
        card_rows(rows, cx).into_any_element()
    }
}

/// One line about the thread, without an action.
pub fn quiet_line(glyph: Icon, text: String, cx: &App) -> Div {
    div()
        .row()
        .gap(px(8.))
        .min_h(px(24.))
        .text_color(cx.colors().text_faint)
        .child(icon(glyph).size(px(size::ICON_SMALL)))
        .child(div().fill().truncate().child(text))
}
