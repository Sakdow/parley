//! The question that waits, just above the message to write. One at a time.

use super::ThreadView;
use crate::{
    client::Ask as _,
    go::{self, Overlay, Target},
    words,
};
use protocol::*;
use ui::prelude::*;

impl ThreadView {
    pub(super) fn banner(&mut self, decision: &Decision, cx: &mut Context<Self>) -> AnyElement {
        let id = decision.id.clone();
        let answer = |answer: Answer| {
            let decision = id.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.command(Command::Decide { decision: decision.clone(), answer: answer.clone() });
            }
        };
        let written = self.writes_here(cx);
        let this = cx.weak_entity();
        let refuse = || {
            let (this, decision) = (this.clone(), id.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.refuse(&decision, window, cx));
            }
        };
        let key = SharedString::from(format!("decision-{id}"));
        let button = |id: &'static str, label: &'static str| Button::new(id, label).small();
        match &decision.kind {
            DecisionKind::Permission { tool, verb, target, rule, .. } => {
                let always = rule.is_some();
                div()
                    .child(
                        Banner::new(key, permission_text(tool, *verb, target, cx))
                            .child(
                                button("deny", "Decline")
                                    .quiet()
                                    .when(written, |button| button.key("Enter"))
                                    .on_click(refuse()),
                            )
                            .when(always, |banner| {
                                banner
                                    .child(button("always", "Always").on_click(answer(Answer::Allow { always: true })))
                            })
                            .child(
                                button("allow", "Allow")
                                    .primary()
                                    .when(!written, |button| button.key("Enter"))
                                    .on_click(answer(Answer::Allow { always: false })),
                            ),
                    )
                    .into_any_element()
            }
            DecisionKind::Question { text, choices, many } => self.question(decision, text, choices, *many, cx),
            DecisionKind::Rule(rule) => Banner::new(key, sentence("Proposed rule for", &rule.folder, ""))
                .child(button("deny", "Decline").quiet().on_click(answer(Answer::Dismiss)))
                .child(button("read", "Read rule").on_click(go::open(Overlay::Rule(decision.id.clone()))))
                .into_any_element(),
            DecisionKind::Stale(line) => {
                let place = format!("{}, line {}", line.path, line.line);
                Banner::new(key, sentence("Instruction looks wrong:", &place, &finding(&line.finding)))
                    .child(button("deny", "Ignore").quiet().on_click(answer(Answer::Dismiss)))
                    .child(button("read", "Fix").on_click(go::open(Overlay::Rule(decision.id.clone()))))
                    .into_any_element()
            }
            DecisionKind::Conflict { repo, path } => {
                let target = Target::File { repo: repo.clone(), path: path.clone(), line: None };
                Banner::new(key, sentence("You and Claude both edited", words::file_name(path), ""))
                    .child(button("see", "View").quiet().on_click(go::go(target)))
                    .child(button("mine", "Keep mine").on_click(answer(Answer::Keep { side: Side::Yours })))
                    .child(button("his", "Keep Claude’s").on_click(answer(Answer::Keep { side: Side::Claude })))
                    .into_any_element()
            }
            DecisionKind::MessagesReady { pull, count } => {
                let text = words::ready_messages(*count);
                let target = Target::Pull { pull: pull.clone(), path: None, line: None };
                let close = answer(Answer::Dismiss);
                Banner::new(key, text)
                    .child(button("read", "Review").on_click(move |event, window, cx| {
                        close(event, window, cx);
                        window.dispatch_action(Box::new(go::Go(target.clone())), cx);
                    }))
                    .into_any_element()
            }
            DecisionKind::Withdraw { pull, point, title, reason } => {
                let anchor = cx.replica().messages.get(point).map(|message| message.anchor.clone());
                let target = Target::Pull {
                    pull: pull.clone(),
                    path: anchor.as_ref().map(|anchor| anchor.path.clone()),
                    line: anchor.map(|anchor| anchor.line),
                };
                Banner::new(key, format!("Remove “{title}”?"))
                    .detail(reason.clone())
                    .stacked()
                    .child(button("see-point", "View").quiet().on_click(go::go(target)))
                    .child(button("keep-point", "Keep").on_click(refuse()))
                    .child(button("remove-point", "Remove").primary().on_click(answer(Answer::Allow { always: false })))
                    .into_any_element()
            }
            DecisionKind::Rewrite { pull, point, title, text, reason, .. } => {
                let anchor = cx.replica().messages.get(point).map(|message| message.anchor.clone());
                let target = Target::Pull {
                    pull: pull.clone(),
                    path: anchor.as_ref().map(|anchor| anchor.path.clone()),
                    line: anchor.map(|anchor| anchor.line),
                };
                Banner::new(key, format!("Replace your text of “{title}”?"))
                    .detail(format!("{reason} New text: “{text}”"))
                    .stacked()
                    .child(button("see-point", "View").quiet().on_click(go::go(target)))
                    .child(button("keep-text", "Keep mine").on_click(refuse()))
                    .child(
                        button("replace-text", "Replace").primary().on_click(answer(Answer::Allow { always: false })),
                    )
                    .into_any_element()
            }
            DecisionKind::PullArrived { .. } | DecisionKind::FaultStudied { .. } => {
                Banner::new(key, "New item in the sidebar")
                    .child(button("deny", "Close").quiet().on_click(answer(Answer::Dismiss)))
                    .into_any_element()
            }
        }
    }

    /// The message box has words for the question on the screen.
    pub(super) fn writes_here(&self, cx: &App) -> bool {
        !self.composer.read(cx).is_empty(cx) && self.elsewhere(cx).is_none()
    }

    /// The words of the message box say why.
    fn refuse(&mut self, decision: &DecisionId, window: &mut Window, cx: &mut Context<Self>) {
        if self.writes_here(cx) {
            return self.composer.update(cx, |composer, cx| composer.submit(SendWhen::Now, window, cx));
        }
        cx.command(Command::Decide { decision: decision.clone(), answer: Answer::Deny { reason: None } });
    }

    /// While a question, a permission or a plan waits, the message is the answer. False when nothing waits for words.
    /// An answer takes no files, so they stay in the box.
    pub(super) fn answer(
        &mut self,
        text: &str,
        files: &[Attachment],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(decision) = self.decision(cx).filter(|_| self.elsewhere(cx).is_none()) else { return false };
        let is_question = matches!(decision.kind, DecisionKind::Question { .. });
        let takes_words = matches!(
            decision.kind,
            DecisionKind::Question { .. }
                | DecisionKind::Permission { .. }
                | DecisionKind::Withdraw { .. }
                | DecisionKind::Rewrite { .. }
        );
        if !takes_words {
            return false;
        }
        let decision = decision.id.clone();
        for file in files {
            self.composer.update(cx, |composer, cx| composer.attach(file.clone(), cx));
        }
        if text.is_empty() && !(is_question && !self.picked.is_empty()) {
            go::tell("An answer needs words. The files stay here.", None, window, cx);
            return true;
        }
        if !files.is_empty() {
            go::tell("An answer takes no files. They stay for the next message.", None, window, cx);
        }
        let words = (!text.is_empty()).then(|| text.to_string());
        let answer = match is_question {
            true => Answer::Choose { picked: std::mem::take(&mut self.picked), text: words.clone() },
            false => Answer::Deny { reason: words.clone() },
        };
        let sent = cx.command_result(Command::Decide { decision, answer });
        cx.spawn_in(window, async move |this, cx| {
            if let (Err(_), Some(words)) = (sent.await, words) {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.composer.update(cx, |composer, cx| composer.quote(&words, window, cx));
                });
            }
        })
        .detach();
        true
    }

    /// A choice of the question that waits. With one answer it goes at once, with many it is checked.
    pub(super) fn pick(&mut self, index: u32, cx: &mut Context<Self>) {
        let Some(decision) = self.decision(cx).cloned() else { return };
        let DecisionKind::Question { choices, many, .. } = &decision.kind else { return };
        if index as usize >= choices.len() {
            return;
        }
        if !many {
            let answer = Answer::Choose { picked: vec![index], text: None };
            return cx.command(Command::Decide { decision: decision.id.clone(), answer });
        }
        match self.picked.iter().position(|picked| *picked == index) {
            Some(at) => drop(self.picked.remove(at)),
            None => self.picked.push(index),
        }
        cx.notify();
    }

    fn question(
        &mut self,
        decision: &Decision,
        text: &str,
        choices: &[Choice],
        many: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = *cx.colors();
        let id = decision.id.clone();
        let written = self.writes_here(cx);
        let writes = self.own_answer || written;
        let rows = choices.iter().enumerate().map(|(index, choice)| {
            let on = self.picked.contains(&(index as u32));
            let (label, is_advised) = choice.shown();
            ChoiceRow::new(("choice", index), label.to_string(), on)
                .number(index + 1, writes)
                .many(many)
                .detail(choice.detail.clone())
                .advised(is_advised)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(index as u32, cx)))
        });
        let rows: Vec<_> = rows.collect();
        let send = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                if this.writes_here(cx) {
                    return this.composer.update(cx, |composer, cx| composer.submit(SendWhen::Now, window, cx));
                }
                let answer = Answer::Choose { picked: std::mem::take(&mut this.picked), text: None };
                cx.command(Command::Decide { decision: id.clone(), answer });
            })
        };
        let skip = cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.command(Command::Decide { decision: id.clone(), answer: Answer::Dismiss });
        });
        let head = div()
            .flex()
            .items_start()
            .gap(px(9.))
            .child(div().row().flex_none().h(px(20.)).child(Dot::new(Tone::Signal)))
            .child(div().fill().type_title().text_color(c.text_strong).child(text.to_string()))
            .child(
                Button::new("skip", "Skip")
                    .small()
                    .quiet()
                    .tip("Claude goes on without an answer")
                    .on_click(skip)
                    .into_any_element(),
            );
        let reply = many.then(|| {
            let is_empty = self.picked.is_empty() && !written;
            let reply = Button::new("answer", "Reply").small().primary().disabled(is_empty).on_click(send);
            let help = div().fill().type_small().text_color(c.text_faint).child("Check one or more");
            div().row().gap(px(8.)).pl(px(10.)).child(help).child(reply)
        });
        div()
            .id("question")
            .test_support()
            .col()
            .gap(px(4.))
            .pt(px(12.))
            .pb(px(8.))
            .pl(px(14.))
            .pr(px(8.))
            .border_b_1()
            .border_color(c.line_strong)
            .child(head)
            .when(!rows.is_empty(), |el| {
                el.child(div().id("choices").col().max_h(px(320.)).overflow_y_scroll().children(rows))
            })
            .children(reply)
            .into_any_element()
    }
}

fn sentence(before: &str, name: &str, after: &str) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(4.))
        .child(before.to_string())
        .child(div().strong().child(name.to_string()))
        .child(after.to_string())
}

fn permission_text(tool: &str, verb: ToolVerb, target: &str, cx: &App) -> Div {
    let words = match verb {
        ToolVerb::Run => "Claude wants to run",
        ToolVerb::Edit | ToolVerb::Write => "Claude wants to edit",
        ToolVerb::Read => "Claude wants to read",
        ToolVerb::Fetch => "Claude wants to open",
        _ => "Claude wants to use",
    };
    let target = if target.is_empty() { tool } else { target };
    div().col().gap(px(4.)).child(words).child(
        div()
            .id("permission-target")
            .max_h(px(20. * 6.))
            .overflow_y_scroll()
            .type_code()
            .text_color(cx.colors().text_soft)
            .child(target.to_string()),
    )
}

pub fn finding(finding: &Finding) -> String {
    match finding {
        Finding::MissingFile { name } => format!("file {name} is missing"),
        Finding::MissingCommand { name } => format!("command {name} is missing"),
        Finding::NeverLoaded { days } => format!("unread for {days} days"),
        Finding::Contradicted { by } => format!("{by} says otherwise"),
    }
}
