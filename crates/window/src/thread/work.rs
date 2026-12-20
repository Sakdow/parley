use super::{ThreadView, pieces::Tally};
use crate::{
    client::Ask as _,
    go::{self, Target},
    words,
};
use protocol::*;
use std::ops::Range;
use ui::prelude::*;

/// More lines than this do not help to read a group. The last ones say the most.
const MAX_LINES: usize = 200;

impl ThreadView {
    /// The steps between two texts: one line, then each step after a click.
    pub(super) fn work(
        &mut self,
        index: usize,
        at: u32,
        range: Range<u32>,
        running: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(turn) = self.turn(at, cx).cloned() else { return div().into_any_element() };
        let c = *cx.colors();
        let steps: Vec<Step> = cx.replica().open[&self.id]
            .steps
            .get(&turn.id)
            .into_iter()
            .flat_map(|steps| steps.range(range.clone()).map(|(_, step)| step.clone()))
            .filter(|step| step.parent().is_none())
            .collect();
        let key = (at, range.start);
        let opened = self.opened.contains(&key)
            || (Self::is_detailed(cx) && !self.opened.contains(&(at, range.start | 1 << 31)));
        let toggle_key = if Self::is_detailed(cx) { (at, range.start | 1 << 31) } else { key };
        let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(toggle_key, index, cx));

        let spent = turn.ended_at.unwrap_or_else(|| cx.now()).since(turn.started_at);
        let text = if running && steps.is_empty() {
            capital(&words::doing(&Activity::Thinking))
        } else if running {
            self.thread(cx).map(|thread| capital(&words::doing(&thread.activity))).unwrap_or_default()
        } else {
            summary(&Tally::of(steps.iter()), (!Self::is_detailed(cx)).then_some(spent))
        };
        let head = div()
            .id(("work", index))
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(text.clone())
            .aria_expanded(opened)
            .row()
            .gap(px(8.))
            .min_h(px(24.))
            .text_color(if running { c.text_soft } else { c.text_faint })
            .when(!steps.is_empty(), |el| {
                el.cursor_pointer()
                    .tab_index(0)
                    .hover(move |s| s.text_color(c.text))
                    .focus_visible(move |s| s.text_color(c.link))
                    .on_click(toggle)
            })
            .child(div().w(px(size::ICON)).flex().justify_center().child(if running {
                Waves::new().into_any_element()
            } else {
                let glyph = if opened { Icon::ChevronDown } else { Icon::ChevronRight };
                icon(glyph).size(px(size::ICON_SMALL)).into_any_element()
            }))
            .child(div().min_w_0().truncate().child(text));
        if !opened || steps.is_empty() {
            return head.into_any_element();
        }
        let hidden = steps.len().saturating_sub(MAX_LINES);
        let lines: Vec<AnyElement> = steps[hidden..].iter().map(|step| self.step_line(index, step, cx)).collect();
        div()
            .col()
            .gap(px(2.))
            .child(head)
            .child(
                div()
                    .id(("steps", index))
                    .col()
                    .gap(px(2.))
                    .ml(px(7.5))
                    .pl(px(16.))
                    .border_l_1()
                    .border_color(c.line)
                    .when(hidden > 0, |el| {
                        el.child(div().text_color(c.text_faint).child(words::count(hidden, "étape") + " avant"))
                    })
                    .children(lines),
            )
            .into_any_element()
    }

    /// A tool on its own line, when the tools do not group.
    pub(super) fn tool(&mut self, index: usize, at: u32, step: u32, cx: &mut Context<Self>) -> AnyElement {
        let Some(step) = self.step(at, step, cx).cloned() else { return div().into_any_element() };
        let StepBody::Tool(tool) = &step.body else { return div().into_any_element() };
        self.tool_line(index, &step, tool, cx)
    }

    fn step_line(&mut self, index: usize, step: &Step, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        match &step.body {
            StepBody::Say { text, .. } => {
                let text = markdown(("said", step.index as usize), text.clone(), cx);
                div().py(px(4.)).text_color(c.text_soft).child(text).into_any_element()
            }
            StepBody::Think { text, .. } => div()
                .row()
                .items_start()
                .gap(px(8.))
                .py(px(2.))
                .text_color(c.text_faint)
                .child(icon(Icon::Pulse).size(px(size::ICON_SMALL)).mt(px(3.)))
                .child(div().fill().child(first_line(text)))
                .into_any_element(),
            StepBody::Raw { kind, .. } => super::draw::quiet_line(Icon::Message, kind.clone(), cx).into_any_element(),
            StepBody::Tool(tool) => self.tool_line(index, step, tool, cx),
        }
    }

    fn tool_line(&mut self, index: usize, step: &Step, tool: &ToolStep, cx: &mut Context<Self>) -> AnyElement {
        if tool.verb == ToolVerb::Agent {
            return self.agent_line(tool, cx);
        }
        let c = *cx.colors();
        let full = cx.replica().settings.detail == Detail::Full;
        let opened = full || self.steps.contains(&step.id) != super::command::opens_alone(tool);
        let place = self.place_of(&tool.target, cx);
        let is_file = matches!(tool.verb, ToolVerb::Read | ToolVerb::Edit | ToolVerb::Write);
        let toggle = {
            let id = step.id.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.steps.remove(&id) {
                    this.steps.insert(id.clone());
                }
                this.resize(index, cx);
            })
        };
        let end = match (&tool.state, &tool.cause) {
            (ToolState::Failed, _) => {
                let code = tool.output.as_ref().and_then(|blob| super::command::exit_code(&blob.head).0);
                let failed = code.map_or_else(|| "échec".to_string(), |code| format!("échec, code {code}"));
                div().text_color(c.removed).child(failed).into_any_element()
            }
            (ToolState::Refused, _) => div().text_color(c.signal_text).child("refusé").into_any_element(),
            (ToolState::Running, _) => Waves::new().into_any_element(),
            (_, Some(cause)) => div().child(format!("cité par {cause}")).into_any_element(),
            (_, None) => div().into_any_element(),
        };
        let row = div()
            .id(("step", step.index as usize))
            .test_support()
            .role(gpui_kit::accesskit::Role::Button)
            .aria_label(format!("{} {}", verb(tool), target(tool)).trim().to_string())
            .tab_index(0)
            .row()
            .gap(px(8.))
            .min_h(px(24.))
            .text_color(c.text_soft)
            .cursor_pointer()
            .hover(move |s| s.text_color(c.text))
            .focus_visible(move |s| s.text_color(c.link))
            .when(tool.parent.is_some(), |el| el.pl(px(16.)))
            .child(icon(glyph(tool.verb)).size(px(size::ICON_SMALL)).text_color(c.text_faint))
            .child(div().flex_none().child(verb(tool)))
            .child(div().fill().truncate().type_code().text_color(c.text_faint).child(target(tool)))
            .child(div().flex_none().type_small().text_color(c.text_faint).child(end));
        let row = match place {
            Some((repo, path)) if is_file => row.on_click(go::go(Target::File { repo, path, line: None })),
            _ => row.on_click(toggle),
        };
        let output = tool.output.as_ref().filter(|output| opened && !output.head.trim().is_empty());
        let output = output.map(|blob| match super::command::opens_alone(tool) {
            true => self.failed_output(index, step, tool, blob, cx),
            false => self.output(index, step.id.clone(), blob.head.clone(), cx),
        });
        div().col().child(row).children(output).into_any_element()
    }

    /// The file that a step names, in one of the repositories of the thread.
    fn place_of(&self, target: &str, cx: &App) -> Option<(RepoId, String)> {
        let replica = cx.replica();
        let thread = replica.threads.get(&self.id)?;
        if !target.starts_with('/') {
            return Some((thread.repos().next()?.clone(), target.into()));
        }
        replica.repos.values().find_map(|repo| {
            let path = std::path::Path::new(target).strip_prefix(&repo.path).ok()?;
            Some((repo.id.clone(), path.to_string_lossy().into_owned()))
        })
    }
}

fn first_line(text: &str) -> String {
    text.lines().find(|line| !line.trim().is_empty()).unwrap_or_default().to_string()
}

fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// « 48 secondes, 5 fichiers lus, 3 modifiés »
fn summary(tally: &Tally, spent: Option<std::time::Duration>) -> String {
    let plural = |count: usize| if count > 1 { "s" } else { "" };
    let mut parts: Vec<String> = spent.map(words::duration).into_iter().collect();
    if tally.read > 0 {
        parts.push(format!("{} lu{}", words::count(tally.read, "fichier"), plural(tally.read)));
    }
    if tally.changed > 0 {
        let files = if tally.read > 0 { tally.changed.to_string() } else { words::count(tally.changed, "fichier") };
        parts.push(format!("{files} modifié{}", plural(tally.changed)));
    }
    for (count, word) in [
        (tally.commands, "commande"),
        (tally.searches, "recherche"),
        (tally.skills, "skill"),
        (tally.agents, "agent"),
        (tally.others, "outil"),
        (tally.failed, "échec"),
    ] {
        if count > 0 {
            parts.push(words::count(count, word));
        }
    }
    if parts.is_empty() { "Réflexion".into() } else { capital(&parts.join(", ")) }
}

fn glyph(verb: ToolVerb) -> Icon {
    match verb {
        ToolVerb::Read => Icon::Eye,
        ToolVerb::Edit | ToolVerb::Write => Icon::Edit,
        ToolVerb::Run => Icon::Terminal,
        ToolVerb::Search => Icon::Search,
        ToolVerb::Fetch => Icon::Cloud,
        ToolVerb::Skill => Icon::Skill,
        ToolVerb::Agent => Icon::Layers,
        ToolVerb::Plan => Icon::Goal,
        ToolVerb::Server => Icon::Link,
        ToolVerb::App => Icon::Window,
        ToolVerb::Other => Icon::Pulse,
    }
}

pub(super) fn verb(tool: &ToolStep) -> String {
    match tool.verb {
        ToolVerb::Read => "Lit".into(),
        ToolVerb::Edit => "Modifie".into(),
        ToolVerb::Write => "Écrit".into(),
        ToolVerb::Run => "Lance".into(),
        ToolVerb::Search => "Cherche".into(),
        ToolVerb::Fetch => "Ouvre".into(),
        ToolVerb::Skill => "Charge le skill".into(),
        ToolVerb::Agent => "Confie à un agent".into(),
        ToolVerb::Plan => "Planifie".into(),
        ToolVerb::Server => "Appelle".into(),
        ToolVerb::App => own_tool(&tool.name).unwrap_or(&tool.name).into(),
        ToolVerb::Other if tool.name == "ToolSearch" => "Charge un outil".into(),
        ToolVerb::Other => tool.name.clone(),
    }
}

fn target(tool: &ToolStep) -> String {
    if let Some(todos) = tool.input.get("todos").and_then(|todos| todos.as_array()).filter(|_| tool.name == "TodoWrite")
    {
        return words::count(todos.len(), "étape");
    }
    let own = tool.verb == ToolVerb::App && own_tool(&tool.name).is_some();
    if own { String::new() } else { first_line(&tool.target) }
}

/// What Claude does with a tool of the app.
fn own_tool(name: &str) -> Option<&'static str> {
    Some(match name.rsplit("__").next()? {
        "open_in_face" => "Montre le code",
        "ask_decision" => "Pose une question",
        "propose_rule" => "Propose une règle",
        "report_turn" => "Écrit le compte rendu",
        "answer_objective" => "Répond à un objectif",
        "add_review_message" => "Écrit un message de review",
        "read_review" => "Relit la review",
        "classify_error" => "Classe l’erreur",
        "propose_fix" => "Propose une correction",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn each_tool_of_the_app_has_its_words() {
        let without: Vec<_> = core_logic::tools::descriptions()
            .into_iter()
            .map(|(name, _)| name)
            .filter(|name| own_tool(name).is_none())
            .collect();
        assert_eq!(without, Vec::<String>::new());
        assert_eq!(own_tool("mcp__app__report_turn"), Some("Écrit le compte rendu"));
    }

    #[test]
    fn the_line_says_the_time_then_what_claude_did() {
        let tally = Tally { read: 5, changed: 3, ..Tally::default() };
        assert_eq!(summary(&tally, Some(Duration::from_secs(48))), "48 secondes, 5 fichiers lus, 3 modifiés");
        let tally = Tally { changed: 1, commands: 2, ..Tally::default() };
        assert_eq!(summary(&tally, None), "1 fichier modifié, 2 commandes");
        assert_eq!(summary(&Tally::default(), None), "Réflexion");
    }
}
