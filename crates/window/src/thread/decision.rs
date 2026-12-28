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
    /// A question that Claude asked with `ask_decision`, its choices, and the answer of the user.
    pub(super) fn asked(&mut self, turn: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(StepBody::Tool(tool)) = self.step(turn, step, cx).map(|step| &step.body) else {
            return gpui_kit::Empty.into_any_element();
        };
        let text = |value: &serde_json::Value, key: &str| {
            value.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_string()
        };
        let choices: Vec<Choice> = match tool.input.get("choices").and_then(serde_json::Value::as_array) {
            Some(list) => list.iter().map(|c| Choice { label: text(c, "label"), detail: text(c, "detail") }).collect(),
            None => Vec::new(),
        };
        let reply = tool.output.as_ref().map_or("", |output| output.head.as_str());
        let (picked, own) = answer_of(reply, &choices);
        let card = AskedQuestion::new(("asked", step as usize), text(&tool.input, "question"));
        let card = choices.into_iter().fold(card, |card, choice| card.choice(choice.label, choice.detail));
        card.picked(picked).own(own).into_any_element()
    }

    pub(super) fn banner(&mut self, decision: &Decision, cx: &mut Context<Self>) -> AnyElement {
        let id = decision.id.clone();
        let answer = |answer: Answer| {
            let decision = id.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.command(Command::Decide { decision: decision.clone(), answer: answer.clone() });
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
                            .child(button("deny", "Decline").quiet().on_click(answer(Answer::Deny { reason: None })))
                            .when(always, |banner| {
                                banner
                                    .child(button("always", "Always").on_click(answer(Answer::Allow { always: true })))
                            })
                            .child(
                                button("allow", "Allow")
                                    .primary()
                                    .key("Enter")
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
                let text = format!("{} to review", words::count(*count as usize, "message"));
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
                    .child(button("keep-point", "Keep").on_click(answer(Answer::Deny { reason: None })))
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
                    .child(button("keep-text", "Keep mine").on_click(answer(Answer::Deny { reason: None })))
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

    /// A choice of the question that waits. With one answer it goes at once, with many it is checked. The choice
    /// after the last one is the answer of the user in their own words.
    pub(super) fn pick(&mut self, index: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(decision) = self.decision(cx).cloned() else { return };
        let DecisionKind::Question { choices, many, .. } = &decision.kind else { return };
        if index as usize == choices.len() {
            self.own_answer = !self.own_answer;
            self.composer.focus_handle(cx).focus(window, cx);
            return cx.notify();
        }
        if index as usize > choices.len() {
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
        let written = !self.composer.read(cx).is_empty(cx);
        let own = self.own_answer || written;
        let other = Choice { label: "Other".into(), detail: "Type your own answer".into() };
        let listed = choices.iter().chain((!choices.is_empty()).then_some(&other));
        let rows = listed.enumerate().map(|(index, choice)| {
            let on = if index == choices.len() { own } else { self.picked.contains(&(index as u32)) };
            let pick = cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(index as u32, window, cx));
            let content = if choice.detail.is_empty() {
                div().child(choice.label.clone())
            } else {
                two_lines(choice.label.clone(), choice.detail.clone(), cx)
            };
            Row::new(("choice", index))
                .name(choice.label.clone())
                .selected(on)
                .py(px(5.))
                .start(
                    div()
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .border_1()
                        .border_color(if on { c.text } else { c.line_strong })
                        .type_key()
                        .text_color(c.text_faint)
                        .child(if on {
                            icon(Icon::Check).size(px(12.)).into_any_element()
                        } else {
                            (index + 1).to_string().into_any_element()
                        }),
                )
                .child(content)
                .on_click(pick)
        });
        let rows: Vec<_> = rows.collect();
        let send = {
            let id = id.clone();
            cx.listener(move |this, _: &ClickEvent, window, cx| {
                if !this.composer.read(cx).is_empty(cx) {
                    return this.composer.update(cx, |composer, cx| composer.submit(SendWhen::Now, window, cx));
                }
                let answer = Answer::Choose { picked: std::mem::take(&mut this.picked), text: None };
                cx.command(Command::Decide { decision: id.clone(), answer });
            })
        };
        let skip = cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.command(Command::Decide { decision: id.clone(), answer: Answer::Dismiss });
        });
        let help = match (choices.len(), many) {
            (0, _) => "Type your answer below.".to_string(),
            _ if own => "Type your answer below, then Enter.".to_string(),
            (count, false) => format!("Pick an answer or press 1–{}.", (count + 1).min(9)),
            (_, true) => "Check one or more, then Reply.".to_string(),
        };
        div()
            .id("question")
            .test_support()
            .col()
            .gap(px(8.))
            .pt(px(10.))
            .pb(px(20.))
            .px(px(12.))
            .mb(px(-12.))
            .border_1()
            .border_color(c.line_strong)
            .rounded_t(px(size::RADIUS_CARD))
            .bg(c.pane)
            .child(
                div()
                    .row()
                    .gap(px(8.))
                    .type_small()
                    .text_color(c.signal_text)
                    .child(icon(Icon::Message).size(px(size::ICON_SMALL)))
                    .child(div().fill().child("Question from Claude"))
                    .child(
                        Button::new("skip", "Skip")
                            .small()
                            .quiet()
                            .tip("Claude goes on without an answer")
                            .on_click(skip),
                    ),
            )
            .child(div().text_color(c.text).child(text.to_string()))
            .when(!rows.is_empty(), |el| {
                el.child(div().id("choices").col().mx(px(-6.)).max_h(px(300.)).overflow_y_scroll().children(rows))
            })
            .child(div().row().gap(px(8.)).child(div().fill().type_small().text_color(c.text_faint).child(help)).when(
                many,
                |el| {
                    el.child(
                        Button::new("answer", "Reply")
                            .small()
                            .primary()
                            .disabled(self.picked.is_empty() && !written)
                            .on_click(send),
                    )
                },
            ))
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

/// The choices that the user picked in the reply to Claude, then their own words. The reply is the picked labels, then
/// the own words, with ", " between them. The longest label that fits wins.
fn answer_of(reply: &str, choices: &[Choice]) -> (Vec<usize>, String) {
    let reply = reply.trim();
    if reply == NO_ANSWER {
        return (Vec::new(), String::new());
    }
    let mut picked = Vec::new();
    let mut rest = reply;
    while let Some((index, after)) = next_pick(rest, choices, &picked) {
        picked.push(index);
        rest = after.strip_prefix(", ").unwrap_or(after);
    }
    (picked, rest.to_string())
}

/// The choice at the start of `rest`, and the text after it.
fn next_pick<'a>(rest: &'a str, choices: &[Choice], picked: &[usize]) -> Option<(usize, &'a str)> {
    let found = choices.iter().enumerate().filter_map(|(index, choice)| {
        let after = rest.strip_prefix(choice.label.as_str())?;
        let ends = after.is_empty() || after.starts_with(", ");
        (ends && !choice.label.is_empty() && !picked.contains(&index)).then_some((index, after))
    });
    found.min_by_key(|(_, after)| after.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices(labels: &[&str]) -> Vec<Choice> {
        labels.iter().map(|label| Choice { label: (*label).into(), detail: String::new() }).collect()
    }

    #[test]
    fn the_reply_gives_the_picked_choices_then_the_words_of_the_user() {
        let list = choices(&["Tea", "Coffee", "Tea, cold"]);
        assert_eq!(answer_of("Coffee", &list), (vec![1], String::new()));
        assert_eq!(answer_of("Coffee, Tea", &list), (vec![1, 0], String::new()));
        assert_eq!(answer_of("Tea, cold", &list), (vec![2], String::new()));
        assert_eq!(answer_of("Tea, iced", &list), (vec![0], "iced".into()));
        assert_eq!(answer_of("Coffee, but no sugar", &list), (vec![1], "but no sugar".into()));
        assert_eq!(answer_of("Water", &list), (Vec::new(), "Water".into()));
        assert_eq!(answer_of(NO_ANSWER, &list), (Vec::new(), String::new()));
    }
}
