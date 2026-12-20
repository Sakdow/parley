use super::{Piece, ThreadView, ci};
use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use gpui_kit::component::text::TextViewState;
use protocol::*;
use std::rc::Rc;
use ui::{Place, prelude::*};

/// A message of the user can be a long log. The rest shows after a click.
const LINES: usize = 14;

impl ThreadView {
    pub(super) fn piece(
        &mut self,
        index: usize,
        piece: &Piece,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
            Piece::Messages { pull, .. } => self.messages(pull, window, cx),
            Piece::AgentHead { turn, step } => self.agent_head(*turn, *step, cx),
            Piece::AgentEnd { turn, step, .. } => self.agent_end(index, *turn, *step, cx),
        }
    }

    pub(super) fn turn<'a>(&self, index: u32, cx: &'a App) -> Option<&'a Turn> {
        cx.replica().open.get(&self.id)?.turns.get(&index)
    }

    pub(super) fn step<'a>(&self, turn: u32, step: u32, cx: &'a App) -> Option<&'a Step> {
        let open = cx.replica().open.get(&self.id)?;
        open.steps.get(&open.turns.get(&turn)?.id)?.get(&step)
    }

    fn you(&mut self, index: usize, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx).cloned() else { return div().into_any_element() };
        if let Some(editor) = self.edit_box(at, cx) {
            return editor;
        }
        let c = *cx.colors();
        let caption = match &turn.origin {
            Origin::Objective { .. } => Some((Icon::Goal, String::from("Review lancée"))),
            Origin::Fix { .. } => Some((Icon::Edit, "Correction d’un message de review".into())),
            Origin::Fresh { .. } => Some((Icon::Refresh, "Fil reparti à neuf, avec le résumé du précédent".into())),
            Origin::Fault { .. } => Some((Icon::Bug, "Erreur de l’app à étudier".into())),
            Origin::Cure { .. } => Some((Icon::Bug, "Correction d’une erreur de l’app".into())),
            _ if turn.state == TurnState::Queued && turn.sent => {
                Some((Icon::Clock, "Claude le lit à la prochaine étape".into()))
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
            .gap(px(6.))
            .bg(c.raised)
            .rounded(px(8.))
            .px(px(12.))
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
                    .when(long && !opened, |el| el.max_h(px(22. * LINES as f32)).overflow_hidden())
                    .child(prose(&text, cx)),
            )
            .when(long, |el| {
                let label = if opened { "Réduire" } else { "Tout afficher" };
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
            .child(CopyButton::new(SharedString::from(format!("copy-{at}-{}", u32::MAX)), text, "Copier"))
            .child(menu)
            .into_any_element()
    }

    /// Puts the files back as they were at the checkpoint. `close` runs after the choice, or after a click outside.
    pub(super) fn restore_menu(
        &self,
        checkpoint: CheckpointId,
        close: impl Fn(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.weak_entity();
        let close = Rc::new(close);
        let menu = Menu::new("restore-menu")
            .width(330.)
            .title("Les fichiers reviennent comme avant ce message")
            .item("Restaurer les fichiers", {
                let (this, close) = (this.clone(), close.clone());
                move |_, _, cx| {
                    cx.command(Command::Restore { checkpoint: checkpoint.clone() });
                    let _ = this.update(cx, |this, cx| close(this, cx));
                }
            })
            .icon(Icon::Restore)
            .detail("La conversation reste. Claude reçoit la liste des fichiers.");
        floating(Place::BelowRight, menu, move |_, cx| {
            let _ = this.update(cx, |this, cx| close(this, cx));
        })
        .into_any_element()
    }

    fn event(&self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx) else { return div().into_any_element() };
        let number = |pull: &PullId| cx.replica().pulls.get(pull).map_or(0, |pull| pull.number);
        let (glyph, text) = match &turn.origin {
            Origin::Joined { pull } => (Icon::Pull, format!("Review de la PR #{} jointe, puis détachée", number(pull))),
            Origin::Detached { pull } => (Icon::Pull, format!("Review de la PR #{} détachée", number(pull))),
            Origin::Restored { files, .. } => {
                (Icon::Restore, format!("{} à leur état précédent", words::count(*files as usize, "fichier")))
            }
            Origin::Background => (Icon::Clock, "Une tâche de fond est finie. Claude reprend.".into()),
            _ => (Icon::Clock, String::new()),
        };
        quiet_line(glyph, text, cx).into_any_element()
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
                    .child(CopyButton::new(SharedString::from(format!("copy-{at}-{step}")), text, "Copier")),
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
                    .child(
                        div()
                            .text_color(c.text_soft)
                            .child(format!("Message de Claude Code que l’app ne connaît pas : {kind}")),
                    )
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
                    Some(TurnFailure::NotSent(refusal)) => ("Le message n’est pas parti", words::refusal_line(refusal)),
                    _ => ("Le tour s’est arrêté sur une erreur", reason.clone()),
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
            TurnState::Interrupted => quiet_line(Icon::Pause, "Interrompu".into(), cx).into_any_element(),
            _ => quiet_line(Icon::Stop, "Arrêté à ta demande".into(), cx).into_any_element(),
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
                title: "Fichiers modifiés".into(),
                detail: String::new(),
                ask: None,
                files: turn.changed.iter().map(|file| file.path.clone()).collect(),
                found: false,
                settled: false,
            });
        }
        // The card of the changes under the report gives the files and their size.
        let card = cx.replica().open.get(&self.id).and_then(super::pieces::changes_turn) == Some(at);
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
                    format!("Changé sans être dans le compte rendu : {}", words::join(names))
                }
                ReportKind::Unasked => format!("En plus de ta demande : {}", item.title),
                _ => item.title.clone(),
            };
            let row = Row::new(("report", at as usize * 100 + index))
                .name(title.clone())
                .rounded(px(0.))
                .px(px(12.))
                .py(px(7.))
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
                    row.end(Button::new(("ask", index), "Le faire").small().on_click(run))
                }
                (_, Some(repo)) if shows_files => {
                    let target = Target::Changes { repo: repo.clone(), path: item.files.first().cloned() };
                    row.end(icon(Icon::ChevronRight).text_color(c.text_faint)).on_click(go::go(target))
                }
                _ => row,
            }
        });
        let rows: Vec<_> = rows.collect();
        card_rows(rows, cx).into_any_element()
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
