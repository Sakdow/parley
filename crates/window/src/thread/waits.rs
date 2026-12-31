//! What goes on after the end of a turn: a command or an agent. Claude starts again when it ends.

use super::ThreadView;
use crate::{client::Ask as _, words};
use protocol::{Command, Step, StepBody, ThreadStatus, ToolState, ToolStep, ToolVerb, gist, replica::OpenThread};
use ui::prelude::*;

/// The names that the line has a place for.
const NAMES: usize = 3;

impl ThreadView {
    /// What still runs while Claude does nothing, since when, and the button that stops it.
    pub(super) fn waits(&self, cx: &App) -> Option<AnyElement> {
        let thread = self.thread(cx).filter(|thread| thread.status == ThreadStatus::Idle && thread.launched > 0)?;
        let launched = cx.replica().open.get(&self.id).map(launched).unwrap_or_default();
        let left: Vec<_> = launched.iter().filter(|(_, tool)| !tool.stopped).collect();
        let (agents, commands) = match (launched.len(), left.len()) {
            // The turn that started them is older than the ones that the window has.
            (0, _) => (thread.agents.len(), (thread.launched as usize).saturating_sub(thread.agents.len())),
            (_, 0) => return None,
            (_, all) => {
                let agents = left.iter().filter(|(_, tool)| tool.verb == ToolVerb::Agent).count();
                (agents, all - agents)
            }
        };
        let stop = |agent: Option<String>| Command::StopAgents { thread: self.id.clone(), agent };
        let calls = left.iter().filter(|(_, tool)| tool.verb != ToolVerb::Agent);
        let mut stops: Vec<Command> = calls.map(|(_, tool)| stop(Some(tool.call.clone()))).collect();
        stops.extend((agents > 0).then(|| stop(None)));

        let text = SharedString::from(format!("Claude waits for {}", words::launched(agents, commands)));
        let mark = Waves::new().size(size::ICON);
        let mut banner = Banner::new("waits", text.clone()).name(text).mark(mark);
        let names: Vec<String> = left.iter().take(NAMES).map(|(_, tool)| name_of(tool)).collect();
        if let [(step, _)] = left.as_slice() {
            banner = banner.detail(format!("{}, since {}", names.concat(), words::time(step.at, cx.zone())));
        } else if !names.is_empty() {
            banner = banner.detail(names.join(", "));
        }
        if !stops.is_empty() {
            let end = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                stops.iter().for_each(|stop| cx.command(stop.clone()));
            };
            banner = banner.child(Button::new("stop-waits", "Stop").small().before(Icon::Stop).on_click(end));
        }
        Some(banner.into_any_element())
    }
}

/// The agents and the commands without an end, also the ones that the user stopped a moment ago.
fn launched(open: &OpenThread) -> Vec<(&Step, &ToolStep)> {
    let steps = open.turns.values().flat_map(|turn| open.steps_of(&turn.id));
    let running = steps.filter_map(|step| match &step.body {
        StepBody::Tool(tool) if tool.launches() && tool.state == ToolState::Running => Some((step, tool)),
        _ => None,
    });
    running.collect()
}

/// Claude gives a short description to its commands.
fn name_of(tool: &ToolStep) -> String {
    let told = tool.input.get("description").and_then(serde_json::Value::as_str).map(str::trim);
    match told.filter(|told| !told.is_empty()) {
        Some(told) => told.trim_end_matches('.').to_string(),
        None => gist(&tool.target).to_string(),
    }
}
