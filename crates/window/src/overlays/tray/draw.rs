use super::{
    Line, Tray,
    facts::{self, Kind, RuleRow, ServerRow, Source},
};
use crate::{client::Ask as _, words};
use ui::prelude::*;

pub const FILTER: &str = "Filter skills";

/// The chevron of a line that opens what is behind it.
fn turned(open: bool) -> Icon {
    if open { Icon::ChevronDown } else { Icon::ChevronRight }
}

impl Tray {
    fn line(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(line) = self.lines.get(at) else { return no_line() };
        match line {
            Line::Context => self.context(cx),
            Line::Rules => self.rules(cx),
            Line::Skills => panel_group("Skills", None, Vec::new(), cx).into_any_element(),
            Line::Find => self.find(cx),
            Line::Skill(at) => self.skill(*at, cx),
            Line::NoSkill => panel_inside(panel_note(self.no_skill(cx), cx)).into_any_element(),
            Line::MoreSkills => self.more_skills(cx),
            Line::Tools => self.tools(cx),
        }
    }

    fn context(&self, cx: &mut Context<Self>) -> AnyElement {
        let used: u32 = self.parts.iter().map(|part| part.tokens).sum();
        let size = self.fill.map_or(used, |fill| fill.size.max(used)).max(1);
        let parts = self.parts.iter().map(|part| ContextPart {
            name: part.name,
            share: part.tokens as f32 / size as f32,
            words: facts::share(part.tokens, size).into(),
            detail: part.detail.clone().into(),
        });
        let fresh = cx.listener(|this, _: &ClickEvent, _, cx| this.start_fresh(cx));
        let stays = cx.replica().threads.get(&self.thread).is_some_and(|thread| !thread.has_own_row());
        let tip = if stays { "Claude keeps a summary" } else { "A new thread keeps the summary" };
        let fresh = Button::new("fresh", "Free some room").tip(tip).on_click(fresh);
        context_bar(parts.collect(), fresh, cx).into_any_element()
    }

    fn rule(&self, id: (&'static str, usize), rule: &RuleRow, cx: &mut Context<Self>) -> AnyElement {
        let source = rule.source.clone();
        let line = PanelLine::new(id, rule.name.clone())
            .spoken(words::join([rule.name.clone(), rule.place.clone(), rule.detail.clone()]))
            .end(rule.place.clone())
            .detail(rule.detail.clone())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.read_rule(&source, window, cx)));
        match &rule.source {
            Source::Proposed(_) => line.start(Dot::new(Tone::Signal)).chevron(Icon::ChevronRight).into_any_element(),
            _ => line.into_any_element(),
        }
    }

    fn rules(&self, cx: &mut Context<Self>) -> AnyElement {
        let rules = &self.rules;
        let mut lines = Vec::new();
        lines.extend(rules.proposed.iter().enumerate().map(|(at, rule)| self.rule(("rule-new", at), rule, cx)));
        lines.extend(rules.repo.iter().enumerate().map(|(at, rule)| self.rule(("rule", at), rule, cx)));
        if rules.is_grouped() {
            let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.all_mine = !this.all_mine;
                this.lay();
                cx.notify();
            });
            let line = PanelLine::new("mine", words::count(rules.mine.len(), "personal rule"));
            let line = line.end(words::bytes(rules.mine_bytes.into())).chevron(turned(self.all_mine));
            lines.push(line.on_click(toggle).into_any_element());
        }
        if self.all_mine || !rules.is_grouped() {
            lines.extend(rules.mine.iter().enumerate().map(|(at, rule)| self.rule(("rule-mine", at), rule, cx)));
        }
        if !rules.later.is_empty() {
            let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.all_later = !this.all_later;
                this.lay();
                cx.notify();
            });
            let line = PanelLine::new("later", format!("{} later", words::count(rules.later.len(), "rule"))).faint();
            let line = line.detail("Claude reads them with their files").chevron(turned(self.all_later));
            lines.push(line.on_click(toggle).into_any_element());
        }
        if self.all_later {
            lines.extend(rules.later.iter().enumerate().map(|(at, rule)| self.rule(("rule-later", at), rule, cx)));
        }
        panel_group("Rules", None, lines, cx).into_any_element()
    }

    fn find(&self, cx: &mut Context<Self>) -> AnyElement {
        let on = Kind::ALL.iter().position(|(kind, _)| *kind == self.kind).unwrap_or(0);
        let kinds = Kind::ALL
            .iter()
            .zip(self.counts)
            .fold(Segmented::new("kind", on).keeps_keyboard(), |all, ((_, label), count)| all.counted(*label, count));
        let pick = cx.listener(|this, kind: &usize, _, cx| this.show(*kind, cx));
        let field = Field::new(&self.filter, FILTER).icon(Icon::Search);
        let kinds = kinds.on_pick(move |kind, window, cx| pick(&kind, window, cx));
        panel_inside(panel_find(field, kinds)).into_any_element()
    }

    fn skill(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(skill) = self.skills.get(at) else { return no_line() };
        let use_it = cx.listener(move |this, _: &ClickEvent, window, cx| this.use_skill(at, window, cx));
        let end = if skill.loaded { skill.why.clone() } else { "Use".into() };
        let line = PanelLine::new(("skill", at), skill.name.clone())
            .spoken(words::join([skill.name.to_string(), end.to_string(), skill.detail.to_string()]))
            .end(end)
            .detail(skill.detail.clone())
            .selected(self.selected == Some(at))
            .on_click(use_it);
        panel_inside(line).into_any_element()
    }

    fn more_skills(&self, cx: &mut Context<Self>) -> AnyElement {
        let others = self.skills.iter().filter(|skill| !skill.loaded).count();
        let name = match (self.all_skills, others == self.skills.len()) {
            (true, _) => "Hide the others".to_string(),
            (false, true) => words::count(others, "skill"),
            (false, false) => format!("{others} more {}", if others == 1 { "skill" } else { "skills" }),
        };
        let turn = cx.listener(|this, _: &ClickEvent, window, cx| this.turn_skills(window, cx));
        panel_inside(PanelLine::new("more-skills", name).faint().on_click(turn)).into_any_element()
    }

    /// What replaces the skills when there is none to show.
    fn no_skill(&self, cx: &App) -> String {
        let filter = self.text(cx);
        match self.kind {
            _ if !filter.is_empty() => format!("No skills for “{filter}”"),
            Kind::Used => "Claude has not read any yet.".into(),
            Kind::Never => "Each skill ran at least once.".into(),
            Kind::All => "Write the first one in ~/.claude/skills.".into(),
        }
    }

    fn tool(&self, at: usize, row: &ServerRow, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let name = row.name.clone();
        let mute = cx.listener(move |this, on: &bool, _, cx| this.mute(&name, !on, cx));
        let label = format!("{} in this thread", row.name);
        let switch =
            || Switch::new(("server", at), label, row.on).on_toggle(move |on, window, cx| mute(&on, window, cx));
        let Some(fix) = &row.fix else {
            let share = if row.share.is_empty() { String::new() } else { format!("{} of the week", row.share) };
            let said = if row.on { words::join([row.calls.clone(), share]) } else { "Off in this thread".into() };
            return vec![tool_line(row.name.clone(), row.on, said, switch(), cx).into_any_element()];
        };
        let stuck = self.stuck.as_ref().filter(|(server, _)| *server == row.name).map(|(_, why)| why.clone());
        let waits = self.waits_to_reload(cx);
        let state = if waits {
            tool_state(("reload-wait", at), "Restarts with your next message".into(), false, cx)
        } else {
            tool_state(("broken", at), stuck.unwrap_or_else(|| fix.problem.clone()), true, cx)
        };
        // A reload does not sign in. Only the command does.
        let end = if waits || fix.signed_out {
            switch().into_any_element()
        } else {
            let name = row.name.clone();
            let reload = cx.listener(move |this, _: &ClickEvent, _, cx| this.reload(name.clone(), cx));
            Button::new(("reload", at), "Restart").busy(self.reloading.is_some()).on_click(reload).into_any_element()
        };
        vec![
            tool_line(row.name.clone(), true, state, end, cx).into_any_element(),
            panel_note(command_line(("fix", at), fix.command.clone(), cx), cx).into_any_element(),
        ]
    }

    fn tools(&self, cx: &mut Context<Self>) -> AnyElement {
        let is_out = |server: &ServerRow| server.fix.as_ref().is_some_and(|fix| fix.signed_out);
        let all = self.servers.iter().enumerate();
        let (out, here): (Vec<_>, Vec<_>) = all.partition(|(_, server)| is_out(server));
        let (broken, others): (Vec<_>, Vec<_>) = here.into_iter().partition(|(_, server)| server.fix.is_some());
        let short = !self.all_servers && broken.len() + others.len() > facts::SHORT + 1;
        let most = if short { facts::SHORT.saturating_sub(broken.len()) } else { others.len() };
        let hidden = others.len().saturating_sub(most);
        let shown = others.into_iter().take(most).chain(broken);
        let mut lines: Vec<_> = shown.flat_map(|(at, row)| self.tool(at, row, cx)).collect();
        lines.extend(self.signed_out(&out, cx));
        if hidden > 0 {
            let more = cx.listener(|this, _: &ClickEvent, _, cx| {
                this.all_servers = true;
                this.lay();
                cx.notify();
            });
            let name = format!("{hidden} more {}", if hidden == 1 { "tool" } else { "tools" });
            let line = PanelLine::new("more-servers", name).faint().chevron(turned(false));
            lines.push(line.on_click(more).into_any_element());
        }
        let keep = facts::differ(&self.muted, &cx.settings().claude.muted).then(|| {
            let keep = cx.listener(|this, _: &ClickEvent, _, cx| this.mute_by_default(cx));
            let link = text_link("servers-default", "Use for new threads", None, cx);
            link.tooltip(tip("New threads start with these tools on and off")).on_click(keep).into_any_element()
        });
        panel_group("Tools", keep, lines, cx).into_any_element()
    }

    /// The servers that wait for a sign-in. One server has its own line, many of them share one.
    fn signed_out(&self, out: &[(usize, &ServerRow)], cx: &mut Context<Self>) -> Vec<AnyElement> {
        match out {
            [] => return Vec::new(),
            [(at, row)] => return self.tool(*at, row, cx),
            _ => {}
        }
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.all_out = !this.all_out;
            this.lay();
            cx.notify();
        });
        let head = PanelLine::new("signed-out", format!("{} tools signed out", out.len()));
        let names = words::join(out.iter().map(|(_, row)| row.name.to_string()));
        let command = command_line("sign-in", facts::SIGN_IN, cx);
        let mut all = vec![
            head.chevron(turned(self.all_out)).on_click(toggle).into_any_element(),
            panel_note(command, cx).into_any_element(),
        ];
        if self.all_out {
            all.push(panel_note(names, cx).into_any_element());
        }
        all
    }
}

impl Render for Tray {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.tray").entered();
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(DismissEvent));
        let again = cx.listener(|this, _: &ClickEvent, _, cx| this.ask(cx));
        let content = match (&self.equipment, &self.refused) {
            (Some(_), _) => {
                let this = cx.entity();
                let lines = list(self.list.clone(), move |at, _, cx| this.update(cx, |this, cx| this.line(at, cx)));
                lines.size_full().pb(px(20.)).into_any_element()
            }
            (None, Some(refused)) => Empty::new(Icon::Warning, refused.clone(), "Skills and rules not loaded.")
                .child(Button::new("again", "Retry").on_click(again))
                .into_any_element(),
            (None, None) if self.slow => panel_inside(panel_note("Reading skills and rules…", cx)).into_any_element(),
            (None, None) => no_line(),
        };
        side_panel("tray", "Claude’s context", close, content, cx)
            .role(accesskit::Role::Dialog)
            .aria_label("Claude’s context")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::pressed))
    }
}
