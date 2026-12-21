//! The notifications of the desktop. They come only when no window of the app is in front of the user.

use crate::Shared;
use protocol::*;

const MAX_TEXT: usize = 140;
#[cfg(target_os = "linux")]
const OPEN: &str = "Ouvrir";

pub async fn decision(engine: &Shared, id: &DecisionId) {
    if !engine.options.notify || engine.hub.is_watched() {
        return;
    }
    let (text, target) = {
        let state = engine.state();
        let Some(decision) = state.decisions.get(id) else { return };
        if !wanted(&decision.kind, &state.settings.notify) {
            return;
        }
        let thread = decision.thread.as_ref().and_then(|id| state.threads.get(id));
        let title = thread.map(|thread| thread.title.as_str());
        (words(&decision.kind, title, |pull| state.pulls.get(pull)), target(decision))
    };
    match target {
        Some((thread, target)) => show_with_target(engine, text, thread, target),
        None => show(text).await,
    }
}

/// What a click on the notification opens.
fn target(decision: &Decision) -> Option<(ThreadId, ShowTarget)> {
    match &decision.kind {
        DecisionKind::FaultStudied { fault } => {
            Some((decision.thread.clone()?, ShowTarget::Fault { fault: fault.clone() }))
        }
        _ => None,
    }
}

/// A thread finished the work that the user asked for. A click opens it.
pub fn turn_ended(engine: &Shared, id: &TurnId) {
    if !engine.options.notify || engine.hub.is_watched() {
        return;
    }
    let (text, thread) = {
        let state = engine.state();
        let Some(turn) = state.turns.get(id).filter(|_| state.settings.notify.turns) else { return };
        let Some(thread) = state.threads.get(&turn.thread) else { return };
        (end_words(&thread.title, turn), thread.id.clone())
    };
    show_with_target(engine, text, thread, ShowTarget::Thread);
}

/// Someone wrote on a pull request of the user.
pub async fn remarks(engine: &Shared, id: &PullId, count: u32) {
    if !engine.options.notify || engine.hub.is_watched() {
        return;
    }
    let text = {
        let state = engine.state();
        let Some(pull) = state.pulls.get(id).filter(|_| state.settings.notify.remarks) else { return };
        let title = if count == 1 { "1 comment on your PR".into() } else { format!("{count} comments on your PR") };
        (title, short(&format!("#{} {}", pull.number, pull.title)))
    };
    show(text).await;
}

/// The id of the app gives the desktop its name and its icon.
fn notification((title, body): &(String, String)) -> notify_rust::Notification {
    let app = link::app_id(link::dev_build());
    let mut notification = notify_rust::Notification::new();
    notification.appname(&app).icon(&app).summary(title).body(body);
    #[cfg(target_os = "linux")]
    notification.hint(notify_rust::Hint::DesktopEntry(app));
    notification.finalize()
}

async fn show(text: (String, String)) {
    let shown = crate::blocking(move || notification(&text).show().map(drop));
    if let Err(error) = shown.await {
        tracing::info!(%error, "the desktop did not show a notification");
    }
}

/// The desktop can keep a notification for hours. So its wait has its own thread, which does not hold the engine.
#[cfg(target_os = "linux")]
fn show_with_target(engine: &Shared, text: (String, String), thread: ThreadId, target: ShowTarget) {
    let engine = std::sync::Arc::downgrade(engine);
    let work = move || match notification(&text).action("default", OPEN).show() {
        Ok(shown) => shown.wait_for_action(|action| {
            if let Some(engine) = engine.upgrade().filter(|_| action == "default") {
                engine.live(Live::Show { thread, target });
            }
        }),
        Err(error) => tracing::info!(%error, "the desktop did not show a notification"),
    };
    if let Err(error) = std::thread::Builder::new().name("notification".into()).spawn(work) {
        tracing::warn!(%error, "a notification has no thread");
    }
}

#[cfg(not(target_os = "linux"))]
fn show_with_target(engine: &Shared, text: (String, String), _: ThreadId, _: ShowTarget) {
    engine.tasks.spawn(show(text));
}

fn wanted(kind: &DecisionKind, settings: &Notify) -> bool {
    match kind {
        DecisionKind::PullArrived { .. } => settings.pull_arrived,
        DecisionKind::MessagesReady { .. } => settings.messages_ready,
        // An old line of a rule can wait for the next look at the app.
        DecisionKind::Stale(_) => false,
        _ => settings.decisions,
    }
}

fn words<'a>(
    kind: &DecisionKind,
    thread: Option<&str>,
    pull: impl Fn(&PullId) -> Option<&'a Pull>,
) -> (String, String) {
    let about = |id: &PullId| pull(id).map(|pull| format!("#{} {}", pull.number, pull.title)).unwrap_or_default();
    let (title, body) = match kind {
        DecisionKind::Permission { target, .. } => ("Claude asks for permission", target.clone()),
        DecisionKind::Question { text, .. } => ("Question from Claude", text.clone()),
        DecisionKind::Rule(rule) => ("Proposed rule", rule.path.clone()),
        DecisionKind::Stale(line) => ("Outdated rule", line.path.clone()),
        DecisionKind::PullArrived { pull } => ("Review requested", about(pull)),
        DecisionKind::MessagesReady { pull, count: 1 } => ("1 message to review", about(pull)),
        DecisionKind::MessagesReady { pull, count } => {
            return (format!("{count} messages to review"), short(&about(pull)));
        }
        DecisionKind::FaultStudied { .. } => ("App fix ready", String::new()),
        DecisionKind::Conflict { path, .. } => ("Conflict with Claude", path.clone()),
        DecisionKind::Withdraw { title, .. } => ("Claude wants to remove a point", title.clone()),
        DecisionKind::Rewrite { title, .. } => ("Claude wants to change a point", title.clone()),
    };
    let body = match thread {
        Some(thread) if !thread.is_empty() => format!("{thread}\n{body}"),
        _ => body,
    };
    (title.into(), short(body.trim()))
}

/// "“Copy a message” is done" and what waits for the user: the files to read and what Claude did not do.
fn end_words(title: &str, turn: &Turn) -> (String, String) {
    let title = if title.is_empty() { "Thread" } else { title };
    let title = match turn.state {
        TurnState::Failed { .. } => format!("“{title}” failed"),
        _ => format!("“{title}” is done"),
    };
    let not_done = turn.report.iter().filter(|item| item.kind == ReportKind::NotDone).count();
    let parts: Vec<String> = [
        count(turn.changed.len(), "file to review", "files to review"),
        count(not_done, "item not done", "items not done"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let body = if parts.is_empty() { "Claude answered.".to_string() } else { format!("{}.", parts.join(". ")) };
    (short(&title), body)
}

fn count(count: usize, one: &str, many: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        count => Some(format!("{count} {many}")),
    }
}

fn short(text: &str) -> String {
    match text.char_indices().nth(MAX_TEXT) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::fixtures;

    #[test]
    fn a_click_on_a_correction_opens_its_error() {
        let decision = |kind| Decision { kind, ..fixtures::decision("d", &fixtures::thread("watcher")) };
        let fault = ShowTarget::Fault { fault: "fa".into() };
        let studied = decision(DecisionKind::FaultStudied { fault: "fa".into() });
        assert_eq!(target(&studied), Some(("watcher".into(), fault)));
    }

    #[test]
    fn the_end_of_a_turn_says_what_waits_for_the_user() {
        let thread = fixtures::thread("t");
        let turn = Turn { state: TurnState::Done, ..fixtures::turn("u", &thread, 0) };
        let file = |path: &str| FileStat { repo: "r".into(), path: path.into(), added: 1, removed: 0 };
        let item = |kind| ReportItem {
            kind,
            title: String::new(),
            detail: String::new(),
            ask: None,
            files: Vec::new(),
            found: false,
            settled: false,
        };
        let worked = Turn {
            changed: vec![file("a.rs"), file("b.rs"), file("c.rs")],
            report: vec![item(ReportKind::Done), item(ReportKind::NotDone)],
            ..turn.clone()
        };
        let said = ("“Copy” is done".to_string(), "3 files to review. 1 item not done.".to_string());
        assert_eq!(end_words("Copy", &worked), said);
        assert_eq!(end_words("", &turn), ("“Thread” is done".into(), "Claude answered.".into()));
        let failed = Turn { state: TurnState::Failed { reason: "x".into() }, ..turn };
        assert_eq!(end_words("Copy", &failed).0, "“Copy” failed");
    }

    #[test]
    fn a_notification_says_who_asks_and_what() {
        let pull = Pull { number: 412, title: "Full text".into(), ..fixtures::pull("p") };
        let kind = DecisionKind::MessagesReady { pull: "p".into(), count: 4 };
        assert_eq!(words(&kind, None, |_| Some(&pull)), ("4 messages to review".into(), "#412 Full text".into()));
        let question = DecisionKind::Question { text: "x".repeat(300), choices: Vec::new(), many: false };
        let (_, body) = words(&question, Some("Search"), |_| None);
        assert!(body.starts_with("Search\nxxx") && body.ends_with('…') && body.chars().count() <= MAX_TEXT + 1);
    }
}
