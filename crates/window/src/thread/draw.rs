use super::{Piece, ThreadView};
use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use gpui_kit::component::text::TextViewState;
use protocol::*;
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
            Piece::You { turn, .. } => self.you(index, *turn, cx),
            Piece::Event { turn } => self.event(*turn, cx),
            Piece::Work { turn, from, until, running } => self.work(index, *turn, *from..*until + 1, *running, cx),
            Piece::Think { turn, step } => self.think(*turn, *step, cx),
            Piece::Say { turn, step } => self.text(*turn, *step, cx),
            Piece::Raw { turn, step } => self.raw(index, *turn, *step, cx),
            Piece::Tool { turn, step } => self.tool(index, *turn, *step, cx),
            Piece::Live { .. } => self.live_text(cx),
            Piece::Ended { turn } => self.ended(*turn, cx),
            Piece::Report { turn, .. } => self.report(*turn, cx),
            Piece::Delivery { id, .. } => self.delivery(id, cx),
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
            _ if turn.state == TurnState::Queued => Some((Icon::Clock, "Part à la fin du tour".into())),
            _ => None,
        };
        let long = turn.text.lines().count() > LINES || turn.text.len() > 1_600;
        let opened = self.opened.contains(&(at, u32::MAX));
        let more = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle((at, u32::MAX), index, cx));
        let restore = turn.checkpoint.clone().map(|checkpoint| self.restore_button(at, checkpoint, cx));
        div()
            .id(("you", at as usize))
            .group("you")
            .relative()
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
                    .child(turn.text.clone()),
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
            .children(restore)
            .into_any_element()
    }

    fn restore_button(&self, at: u32, checkpoint: CheckpointId, cx: &mut Context<Self>) -> AnyElement {
        let opened = self.restore == Some(at);
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
            this.restore = (this.restore != Some(at)).then_some(at);
            cx.notify();
        });
        let this = cx.weak_entity();
        let menu = Menu::new("restore-menu")
            .width(330.)
            .title("Les fichiers reviennent comme avant ce message")
            .item("Restaurer les fichiers", {
                let this = this.clone();
                move |_, _, cx| {
                    cx.command(Command::Restore { checkpoint: checkpoint.clone() });
                    let _ = this.update(cx, |this, cx| {
                        this.restore = None;
                        cx.notify();
                    });
                }
            })
            .icon(Icon::Restore)
            .detail("La conversation reste. Claude reçoit la liste des fichiers.");
        div()
            .absolute()
            .top(px(6.))
            .right(px(6.))
            .when(!opened, |el| el.invisible().group_hover("you", |s| s.visible()))
            .child(
                div()
                    .relative()
                    .child(
                        Button::icon(("restore", at as usize), Icon::Restore, "Revenir avant ce message")
                            .small()
                            .on_click(toggle),
                    )
                    .when(opened, |el| {
                        el.child(floating(Place::BelowRight, menu, move |_, cx| {
                            let _ = this.update(cx, |this, cx| {
                                this.restore = None;
                                cx.notify();
                            });
                        }))
                    }),
            )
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
        let state = self.prose.entry(id).or_insert_with(|| cx.new(|cx| TextViewState::markdown(&text, cx))).clone();
        div().type_message().child(prose(&state, cx)).into_any_element()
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

    fn ended(&self, at: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.turn(at, cx) else { return div().into_any_element() };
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
        let rows = items.into_iter().enumerate().map(|(index, item)| {
            let shows_files = item.kind != ReportKind::NotDone && !item.files.is_empty() && repo.is_some();
            let detail = if shows_files && index == 0 && !turn.changed.is_empty() {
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
        let rows = delivery.steps.iter().enumerate().map(|(index, step)| {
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

/// The result of a command, or a message as it is. The chat is the only part that scrolls: a long output shows its
/// first lines and opens in place.
pub fn output_block(
    text: impl Into<SharedString>,
    whole: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let c = *cx.colors();
    let text = text.into();
    let lines = cx.replica().settings.output_lines as usize;
    let count = text.lines().count();
    let long = shown_lines(&text) > lines;
    let label = match (whole, count) {
        (true, _) => "Réduire".to_string(),
        (false, 0 | 1) => "Voir tout".to_string(),
        (false, count) => format!("Voir les {count} lignes"),
    };
    div()
        .col()
        .bg(c.window)
        .rounded(px(8.))
        .p(px(10.))
        .gap(px(6.))
        .child(
            div()
                .type_code()
                .text_color(c.text_soft)
                .when(long && !whole, |el| el.max_h(px(lines as f32 * size::CODE_LINE)).overflow_hidden())
                .child(text),
        )
        .when(long, |el| {
            el.child(
                div()
                    .id("whole")
                    .role(gpui_kit::accesskit::Role::Button)
                    .aria_expanded(whole)
                    .tab_index(0)
                    .type_small()
                    .text_color(c.text_faint)
                    .cursor_pointer()
                    .hover(move |s| s.text_color(c.text))
                    .focus_visible(move |s| s.text_color(c.link))
                    .on_click(toggle)
                    .child(label),
            )
        })
}

/// The lines that a text takes once wrapped, counted with a narrow line so that a cut never hides its button.
pub(super) fn shown_lines(text: &str) -> usize {
    const NARROW: usize = 80;
    text.lines().map(|line| line.chars().count().div_ceil(NARROW).max(1)).sum()
}
