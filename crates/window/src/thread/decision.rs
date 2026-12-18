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
        let key = SharedString::from(format!("decision-{id}"));
        let button = |id: &'static str, label: &'static str| Button::new(id, label).small();
        match &decision.kind {
            DecisionKind::Permission { tool, verb, target, rule, .. } => {
                let always = rule.is_some();
                div()
                    .child(
                        Banner::new(key, permission_text(tool, *verb, target, cx))
                            .child(
                                button("deny", "Refuser")
                                    .quiet()
                                    .key("Échap")
                                    .on_click(answer(Answer::Deny { reason: None })),
                            )
                            .when(always, |banner| {
                                banner.child(
                                    button("always", "Toujours").on_click(answer(Answer::Allow { always: true })),
                                )
                            })
                            .child(
                                button("allow", "Autoriser")
                                    .primary()
                                    .key("Entrée")
                                    .on_click(answer(Answer::Allow { always: false })),
                            ),
                    )
                    .into_any_element()
            }
            DecisionKind::Question { text, choices, many } => self.question(decision, text, choices, *many, cx),
            DecisionKind::Rule(rule) => Banner::new(key, sentence("Règle proposée pour", &rule.folder, ""))
                .child(button("deny", "Refuser").quiet().on_click(answer(Answer::Dismiss)))
                .child(button("read", "Lire la règle").on_click(go::open(Overlay::Rule(decision.id.clone()))))
                .into_any_element(),
            DecisionKind::Stale(line) => {
                let place = format!("{}, ligne {}", line.path, line.line);
                Banner::new(key, sentence("Une consigne pour Claude semble fausse :", &place, &finding(&line.finding)))
                    .child(button("deny", "Ignorer").quiet().on_click(answer(Answer::Dismiss)))
                    .child(button("read", "Corriger").on_click(go::open(Overlay::Rule(decision.id.clone()))))
                    .into_any_element()
            }
            DecisionKind::Conflict { repo, path } => {
                let target = Target::File { repo: repo.clone(), path: path.clone(), line: None };
                Banner::new(key, sentence("Claude et toi avez modifié", words::file_name(path), ""))
                    .child(button("see", "Voir").quiet().on_click(go::go(target)))
                    .child(button("mine", "Garder le mien").on_click(answer(Answer::Keep { side: Side::Yours })))
                    .child(
                        button("his", "Garder celui de Claude").on_click(answer(Answer::Keep { side: Side::Claude })),
                    )
                    .into_any_element()
            }
            DecisionKind::MessagesReady { pull, count } => {
                let text = format!("{} à relire", words::count(*count as usize, "message"));
                let target = Target::Pull { pull: pull.clone(), path: None, line: None };
                let close = answer(Answer::Dismiss);
                Banner::new(key, text)
                    .child(button("read", "Relire").on_click(move |event, window, cx| {
                        close(event, window, cx);
                        window.dispatch_action(Box::new(go::Go(target.clone())), cx);
                    }))
                    .into_any_element()
            }
            DecisionKind::PullArrived { .. } | DecisionKind::FaultStudied { .. } => {
                Banner::new(key, "Une nouveauté attend dans la barre de gauche")
                    .child(button("deny", "Fermer").quiet().on_click(answer(Answer::Dismiss)))
                    .into_any_element()
            }
        }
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
        let rows = choices.iter().enumerate().map(|(index, choice)| {
            let on = self.picked.contains(&(index as u32));
            let pick = cx.listener(move |this, _: &ClickEvent, _, cx| this.pick(index as u32, cx));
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
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                let answer = Answer::Choose { picked: std::mem::take(&mut this.picked), text: None };
                cx.command(Command::Decide { decision: id.clone(), answer });
            })
        };
        let skip = cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.command(Command::Decide { decision: id.clone(), answer: Answer::Dismiss });
        });
        let help = match (choices.len(), many) {
            (0, _) => "Écris ta réponse dans le champ ci-dessous.".to_string(),
            (count, false) => {
                format!("Clique une réponse ou tape 1 à {}. Tu peux aussi écrire la tienne ci-dessous.", count.min(9))
            }
            (_, true) => {
                "Coche une ou plusieurs réponses, puis Répondre. Tu peux aussi écrire la tienne ci-dessous.".to_string()
            }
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
                    .child(div().fill().child("Claude te pose une question"))
                    .child(
                        Button::new("skip", "Ne pas répondre")
                            .small()
                            .quiet()
                            .tip("Claude continue sans ta réponse")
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
                        Button::new("answer", "Répondre")
                            .small()
                            .primary()
                            .disabled(self.picked.is_empty())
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
        ToolVerb::Run => "Claude veut lancer",
        ToolVerb::Edit | ToolVerb::Write => "Claude veut modifier",
        ToolVerb::Read => "Claude veut lire",
        ToolVerb::Fetch => "Claude veut ouvrir",
        _ => "Claude veut utiliser",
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
        Finding::MissingFile { name } => format!("le fichier {name} n’existe pas"),
        Finding::MissingCommand { name } => format!("la commande {name} n’existe pas"),
        Finding::NeverLoaded { days } => format!("elle n’est jamais lue depuis {days} jours"),
        Finding::Contradicted { by } => format!("{by} dit le contraire"),
    }
}
