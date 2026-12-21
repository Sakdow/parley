use super::{
    Tray,
    facts::{self, Entry, Kind, Mark, Part, RuleRow, ServerRow, SkillRow, Source},
};
use crate::words;
use ui::prelude::*;

pub const FILTER: &str = "Filter skills, rules and MCPs";

const WIDTH: f32 = 820.;
const HEIGHT: f32 = 500.;
const HEAD: f32 = 45.;
const SIDE: f32 = 300.;
const TITLE: f32 = 34.;
const PAD: f32 = 6.;
/// From this part of the context, a new thread is better.
const FULL: u32 = 80;

fn title(text: &'static str, end: impl IntoElement, first: bool, cx: &App) -> Div {
    section_title(text, end, cx)
        .w_full()
        .items_end()
        .h(px(if first { TITLE - 4. } else { TITLE }))
        .px(px(9.))
        .pb(px(5.))
}

/// The color of a part. The conversation is in the color of the text, and in the signal when the context is full.
fn color_of(part: &Part, full: bool, cx: &App) -> Hsla {
    let c = cx.colors();
    match part.mark {
        Mark::Talk if full => c.signal,
        Mark::Talk => c.text_soft,
        Mark::Source { hue, light } => c.hues.at(hue).opacity(if light { 0.5 } else { 1. }),
        Mark::Named => c.hues.of(&part.label),
    }
}

impl Tray {
    fn entry(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        match self.entries.get(at) {
            Some(Entry::Title { text, end }) => title(text, div().child(end.clone()), at == 0, cx).into_any_element(),
            Some(Entry::Skill(row)) => self.skill(at, row, cx).into_any_element(),
            None => div().into_any_element(),
        }
    }

    fn skill(&self, at: usize, row: &SkillRow, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let on = self.selected == Some(at);
        let use_it = cx.listener(move |this, _: &ClickEvent, window, cx| this.use_skill(at, window, cx));
        // A hover style that shows or hides an element makes GPUI paint a child it did not prepaint: the selection does it.
        let point = cx.listener(move |this, _: &MouseMoveEvent, _, cx| {
            if this.selected != Some(at) {
                this.selected = Some(at);
                cx.notify();
            }
        });
        div().on_mouse_move(point).child(
            Row::new(("skill", at))
                .name(words::join([row.name.to_string(), row.detail.to_string(), row.end.clone()]))
                .selected(on)
                .gap(px(10.))
                .start(icon(Icon::Skill).text_color(if row.loaded { c.signal_text } else { c.text_faint }))
                .child(div().max_w(px(280.)).flex_none().truncate().child(row.name.clone()))
                .child(div().fill().truncate().text_color(c.text_faint).child(row.detail.clone()))
                .end(div().flex_none().type_small().when_else(
                    on,
                    |el| el.text_color(c.text_soft).child("Add to message"),
                    |el| el.text_color(c.text_faint).child(row.end.clone()),
                ))
                .on_click(use_it),
        )
    }

    fn rule(&self, id: (&'static str, usize), rule: &RuleRow, cx: &mut Context<Self>) -> Row {
        let c = *cx.colors();
        let source = rule.source.clone();
        let waits = matches!(source, Source::Proposed(_));
        Row::new(id)
            .name(words::join([rule.name.clone(), rule.detail.clone(), rule.end.clone()]))
            .gap(px(10.))
            .start(icon(Icon::Rule).text_color(if waits { c.signal_text } else { c.text_faint }))
            .child(div().max_w_full().flex_shrink_1().truncate().child(rule.name.clone()))
            .child(div().fill().truncate().text_color(c.text_faint).child(rule.detail.clone()))
            .end(div().flex_none().type_small().text_color(c.text_faint).child(rule.end.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.read_rule(&source, window, cx)))
    }

    fn rules(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let rules = &self.rules;
        let grouped = rules.is_grouped() && self.text(cx).is_empty();
        let open = self.all_mine || !grouped;
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.all_mine = !this.all_mine;
            cx.notify();
        });
        div().when(rules.is_read(), |el| {
            el.child(title("Rules read in this thread", words::bytes(rules.total.into()), true, cx))
                .when(grouped, |el| {
                    el.child(
                        Row::new("mine")
                            .name(words::count(rules.mine.len(), "personal rule"))
                            .gap(px(10.))
                            .start(icon(Icon::Rule).text_color(c.text_faint))
                            .child(format!("{} personal rules", rules.mine.len()))
                            .child(
                                icon(if open { Icon::ChevronDown } else { Icon::ChevronRight })
                                    .size(px(12.))
                                    .text_color(c.text_faint),
                            )
                            .end(
                                div()
                                    .type_small()
                                    .text_color(c.text_faint)
                                    .child(words::bytes(rules.mine_bytes.into())),
                            )
                            .on_click(toggle),
                    )
                })
                .when(open, |el| {
                    let rows = rules.mine.iter().enumerate();
                    el.children(
                        rows.map(|(at, rule)| {
                            self.rule(("rule-mine", at), rule, cx).when(grouped, |row| row.pl(px(34.)))
                        }),
                    )
                })
                .children(rules.repo.iter().enumerate().map(|(at, rule)| self.rule(("rule", at), rule, cx)))
                .children(rules.proposed.iter().enumerate().map(|(at, rule)| self.rule(("rule-new", at), rule, cx)))
        })
    }

    /// The rules that Claude reads only if it opens some files.
    fn later(&self, first: bool, cx: &mut Context<Self>) -> Div {
        let rows = self.rules.later.iter().enumerate();
        div()
            .child(title("Rules read later", "with their files", first, cx))
            .children(rows.map(|(at, rule)| self.rule(("rule-later", at), rule, cx)))
    }

    fn server(&self, at: usize, row: &ServerRow, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let name = row.name.clone();
        let mute = cx.listener(move |this, on: &bool, _, cx| this.mute(&name, !on, cx));
        let label = format!("{} in this thread", row.name);
        let line = div()
            .row()
            .gap(px(6.))
            .h(px(size::NAV_ROW))
            .px(px(9.))
            .child(
                div()
                    .max_w_full()
                    .flex_shrink_1()
                    .truncate()
                    .when(!row.on, |el| el.text_color(c.text_faint))
                    .child(row.name.clone()),
            )
            .when(row.fix.is_some(), |el| el.child(Dot::new(Tone::Signal)))
            .child(div().fill().truncate().text_color(c.text_faint).child(if row.on {
                row.calls.clone()
            } else {
                "off in this thread".into()
            }))
            .child(div().type_small().text_color(c.text_faint).child(row.share.clone()))
            .child(div().pl(px(4.)).child(
                Switch::new(("server", at), label, row.on).on_toggle(move |on, window, cx| mute(&on, window, cx)),
            ));
        let Some(fix) = &row.fix else { return line };
        let stuck = self.stuck.as_ref().filter(|(server, _)| *server == row.name).map(|(_, why)| why.clone());
        let is_stuck = stuck.is_some();
        let state = if self.waits_to_reload(cx) {
            let text = "Restarts with your next message";
            div().id(("reload-wait", at)).test_support().text_color(c.text_faint).aria_label(text).fill().child(text)
        } else {
            let problem = stuck.unwrap_or_else(|| fix.problem.clone());
            let state =
                div().id(("broken", at)).test_support().aria_label(problem.clone()).tooltip(tip(problem.clone()));
            state.fill().line_clamp(2).when(is_stuck, |el| el.text_color(c.removed)).child(problem)
        };
        // A reload does not sign in. Only the command does.
        let reload = (!self.waits_to_reload(cx) && !fix.signed_out).then(|| {
            let name = row.name.clone();
            let reload = cx.listener(move |this, _: &ClickEvent, _, cx| this.reload(name.clone(), cx));
            Button::new(("reload", at), "Restart").small().busy(self.reloading.is_some()).on_click(reload)
        });
        div().child(line).child(
            div()
                .col()
                .gap(px(5.))
                .px(px(9.))
                .pb(px(8.))
                .type_small()
                .text_color(c.text_soft)
                .child(div().row().gap(px(8.)).min_h(px(size::BUTTON_SMALL)).child(state).children(reload))
                .child(command_line(("fix", at), fix.command.clone(), cx)),
        )
    }

    fn servers(&self, first: bool, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let is_out = |server: &ServerRow| server.fix.as_ref().is_some_and(|fix| fix.signed_out);
        let all = self.servers.iter().enumerate();
        let (out, here): (Vec<_>, Vec<_>) = all.partition(|(_, server)| is_out(server));
        let (broken, others): (Vec<_>, Vec<_>) = here.into_iter().partition(|(_, server)| server.fix.is_some());
        let short = !self.all_servers && broken.len() + others.len() > facts::SHORT + 1;
        let most = if short { facts::SHORT.saturating_sub(broken.len()) } else { others.len() };
        let hidden = others.len().saturating_sub(most);
        let more = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.all_servers = true;
            cx.notify();
        });
        let part = if self.servers.iter().any(|server| !server.share.is_empty()) { "share of week" } else { "" };
        div()
            .child(title("Connected MCPs", part, first, cx))
            .children(broken.into_iter().chain(others.into_iter().take(most)).map(|(at, row)| self.server(at, row, cx)))
            .when(hidden > 0, |el| {
                el.child(
                    Row::new("more-servers")
                        .name(format!("View {hidden} more MCPs"))
                        .child(div().text_color(c.text_faint).child(format!("{hidden} more")))
                        .end(icon(Icon::ChevronRight).size(px(12.)).text_color(c.text_faint))
                        .on_click(more),
                )
            })
            .when(!out.is_empty(), |el| el.children(self.signed_out(&out, cx)))
    }

    /// The servers that wait for a sign-in. One server has its own line, many of them share one.
    fn signed_out(&self, out: &[(usize, &ServerRow)], cx: &mut Context<Self>) -> Vec<AnyElement> {
        if let [(at, row)] = out {
            return vec![self.server(*at, row, cx).into_any_element()];
        }
        let c = *cx.colors();
        let open = self.all_out || !self.text(cx).is_empty();
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.all_out = !this.all_out;
            cx.notify();
        });
        let title = format!("{} MCPs signed out", out.len());
        let glyph = if open { Icon::ChevronDown } else { Icon::ChevronRight };
        let head = Row::new("signed-out")
            .name(title.clone())
            .gap(px(6.))
            .child(title)
            .child(icon(glyph).size(px(12.)).text_color(c.text_faint))
            .on_click(toggle);
        let mut all = vec![
            head.into_any_element(),
            div()
                .col()
                .gap(px(5.))
                .px(px(9.))
                .pb(px(8.))
                .type_small()
                .text_color(c.text_soft)
                .child("This command signs them in")
                .child(command_line("sign-in", facts::SIGN_IN, cx))
                .into_any_element(),
        ];
        if open {
            let names = out.iter().map(|(_, row)| row.name.clone());
            all.push(
                div()
                    .px(px(9.))
                    .pb(px(6.))
                    .text_color(c.text_faint)
                    .children(names.map(|name| div().truncate().child(name)))
                    .into_any_element(),
            );
        }
        all
    }

    fn context(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let percent = self.fill.map(|fill| fill.percent());
        let full = percent.is_some_and(|percent| percent >= FULL);
        let used: u32 = self.parts.iter().map(|part| part.tokens).sum();
        let size = self.fill.map_or(used, |fill| fill.size.max(used)).max(1) as f32;
        let fresh = cx.listener(|this, _: &ClickEvent, _, cx| this.start_fresh(cx));
        div()
            .col()
            .flex_none()
            .gap(px(7.))
            .px(px(15.))
            .pt(px(11.))
            .pb(px(10.))
            .border_t_1()
            .border_color(c.line)
            .type_small()
            .text_color(c.text_faint)
            .child(
                div()
                    .row()
                    .gap(px(12.))
                    .min_h(px(17.))
                    .child(div().text_color(if full { c.signal_text } else { c.text_soft }).child(match percent {
                        Some(percent) => format!("Context {percent}% full"),
                        None => "Context at first message".into(),
                    }))
                    .child(
                        div().fill().flex().gap(px(2.)).h(px(8.)).rounded_full().overflow_hidden().bg(c.line).children(
                            self.parts.iter().map(|part| {
                                div().h_full().w(relative(part.tokens as f32 / size)).bg(color_of(part, full, cx))
                            }),
                        ),
                    )
                    .when(full, |el| {
                        el.child("A new thread keeps the summary")
                            .child(Button::new("fresh", "Start fresh").small().on_click(fresh))
                    }),
            )
            .child(div().row().flex_wrap().gap_x(px(16.)).gap_y(px(2.)).children(self.parts.iter().map(|part| {
                div()
                    .row()
                    .gap(px(6.))
                    .child(div().size(px(8.)).rounded(px(2.)).bg(color_of(part, full, cx)))
                    .child(part.label.clone())
                    .child(div().text_color(c.text_soft).child(words::thousands(part.tokens.into())))
            })))
    }

    fn footer(&self, cx: &App) -> Div {
        let c = *cx.colors();
        let fixed: u32 = self.parts.iter().filter(|part| !part.is_talk()).map(|part| part.tokens).sum();
        div()
            .row()
            .justify_between()
            .flex_none()
            .h(px(37.))
            .px(px(15.))
            .border_t_1()
            .border_color(c.line)
            .type_small()
            .text_color(c.text_faint)
            .child(format!("{} tokens sent with each message", words::thousands(fixed.into())))
            .child("An MCP that is off sends none")
    }

    /// What replaces the skills when there is none to show.
    fn no_skill(&self, cx: &App) -> Option<(String, &'static str)> {
        if !self.entries.is_empty() {
            return None;
        }
        let filter = self.text(cx);
        Some(match self.kind {
            _ if !filter.is_empty() => {
                (format!("No skills for “{filter}”"), "The filter also searches rules and MCPs.")
            }
            Kind::Used => ("No skills used".into(), "Claude has not read any yet."),
            Kind::Never => ("All used".into(), "Each skill ran at least once."),
            Kind::All => ("No skills".into(), "Write the first one in ~/.claude/skills."),
        })
    }

    fn body(&self, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let this = cx.entity();
        let rows = list(self.list.clone(), move |at, _, cx| this.update(cx, |this, cx| this.entry(at, cx)));
        let (read, later) = (self.rules.is_read(), !self.rules.later.is_empty());
        let servers = !self.servers.is_empty();
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(match self.no_skill(cx) {
                Some((title, detail)) => div().fill().child(Empty::new(Icon::Skill, title, detail)).into_any_element(),
                None => {
                    div().fill().h_full().px(px(PAD)).child(rows.size_full().pt(px(PAD)).pb(px(PAD))).into_any_element()
                }
            })
            .child(
                div()
                    .id("side")
                    .flex_none()
                    .w(px(SIDE))
                    .h_full()
                    .overflow_y_scroll()
                    .border_l_1()
                    .border_color(c.line)
                    .p(px(PAD))
                    .when(!read && !later && !servers, |el| el.child(title("Rules and MCPs", "none", true, cx)))
                    .when(read, |el| el.child(self.rules(cx)))
                    .when(servers, |el| el.child(self.servers(!read, cx)))
                    .when(later, |el| el.child(self.later(!read && !servers, cx))),
            )
    }
}

impl Render for Tray {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.tray").entered();
        let c = *cx.colors();
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent));
        let again = cx.listener(|this, _: &ClickEvent, _, cx| this.ask(cx));
        let pick = cx.listener(|this, kind: &usize, _, cx| this.show(*kind, cx));
        let on = Kind::ALL.iter().position(|(kind, _)| *kind == self.kind).unwrap_or(0);
        let kinds = Kind::ALL
            .iter()
            .zip(self.counts)
            .fold(Segmented::new("kind", on), |all, ((_, label), count)| all.counted(*label, count));
        div()
            .id("tray")
            .role(accesskit::Role::Dialog)
            .aria_label("Claude’s context")
            .floating(cx)
            .type_body()
            .text_color(c.text)
            .col()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .overflow_hidden()
            .capture_key_down(cx.listener(Self::pressed))
            .child(
                div()
                    .row()
                    .flex_none()
                    .h(px(HEAD))
                    .gap(px(8.))
                    .pl(px(14.))
                    .pr(px(12.))
                    .border_b_1()
                    .border_color(c.line)
                    .child(div().fill().child(Field::new(&self.filter, FILTER).icon(Icon::Search).bare()))
                    .child(kinds.on_pick(move |kind, window, cx| pick(&kind, window, cx)))
                    .child(Button::icon("close", Icon::Close, "Close").key("Esc").on_click(close)),
            )
            .map(|el| match (&self.equipment, &self.refused) {
                (Some(_), _) => el.child(self.body(cx)).child(self.context(cx)).child(self.footer(cx)),
                (None, Some(refused)) => el.child(
                    Empty::new(Icon::Warning, refused.clone(), "Skills and rules not loaded.")
                        .child(Button::new("again", "Retry").on_click(again)),
                ),
                (None, None) => el.when(self.slow, |el| {
                    el.child(div().p(px(15.)).text_color(c.text_faint).child("Reading skills and rules…"))
                }),
            })
    }
}
