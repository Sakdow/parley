//! What a ticket is, what waits on it, and what the user does with it. The page Work and the page Tickets use the same.

use super::steps;
use crate::{client::Ask as _, go, reviews::act as review, words};
use protocol::{
    Command, Person, PlannedStep, Pull, Refusal, RepoId, Stand, StepState, Ticket, TicketEdit, TicketId, TicketMove,
    TicketStage, TicketStatus, Work, WorkId, WorkStart, WorkStep, WorkspaceId, stand_of_pull,
};
use ui::prelude::*;

/// The square of a ticket: the icon says its type, and the hue comes from its project.
pub fn mark(ticket: &Ticket) -> WorkMark {
    WorkMark::ticket(icon_of(&ticket.kind), ticket.project().to_string())
}

/// The types of a tracker have the names that its users chose, so a part of the name decides.
pub fn icon_of(kind: &str) -> Icon {
    const WORDS: [(&[&str], Icon); 7] = [
        (&["bug", "defect", "incident", "anomal"], Icon::Bug),
        (&["epic", "initiative", "épopée"], Icon::Layers),
        (&["story", "feature", "improvement", "new", "récit", "amélioration"], Icon::Bulb),
        (&["spike", "research", "study", "analysis"], Icon::Search),
        (&["test"], Icon::Test),
        (&["sub", "sous"], Icon::Branch),
        (&["task", "chore", "tech", "tâche"], Icon::Box),
    ];
    let kind = kind.to_lowercase();
    let found = WORDS.iter().find(|(words, _)| words.iter().any(|word| kind.contains(word)));
    found.map_or(Icon::Ticket, |(_, icon)| *icon)
}

/// The color of the three stages that each status belongs to.
pub fn hue(stage: TicketStage, cx: &App) -> Hsla {
    let c = cx.colors();
    match stage {
        TicketStage::Todo => c.text_soft,
        TicketStage::Doing => c.hues.blue,
        TicketStage::Done => c.added,
    }
}

/// What a ticket misses, or what happens on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    pub line: String,
    /// Claude works on it now.
    pub works: bool,
    /// It waits for the user.
    pub waits: bool,
}

pub fn said(ticket: &Ticket, cx: &App) -> Said {
    if let Some(work) = cx.replica().work_on(&ticket.id) {
        return work_says(work, cx);
    }
    if cx.replica().is_over(ticket) {
        return Said::default();
    }
    if let Some(person) = ticket.assignee.as_ref().filter(|_| !ticket.mine) {
        return Said { line: format!("{} has it", person.name), ..Said::default() };
    }
    let questions = ticket.words().questions.len();
    let line = match questions {
        _ if ticket.body.trim().is_empty() => "No description".to_string(),
        0 => "Nothing missing".into(),
        questions => words::count(questions, "question"),
    };
    Said { line: if ticket.later { format!("{line}, kept for later") } else { line }, ..Said::default() }
}

fn pulls_of<'a>(work: &'a Work, cx: &'a App) -> impl Iterator<Item = &'a Pull> {
    let replica = cx.replica();
    let sent = replica.threads.get(&work.thread).and_then(|thread| thread.delivered.as_ref());
    let made = work.steps.iter().filter_map(WorkStep::shown).flat_map(|result| &result.pulls);
    made.chain(sent).filter_map(|pull| replica.pulls.get(pull))
}

/// The pull request of the work that waits for the user.
pub fn asking<'a>(work: &'a Work, cx: &'a App) -> Option<&'a Pull> {
    pulls_of(work, cx).find(|pull| pull.is_open() && stand_of_pull(pull) == Some(Stand::Yours))
}

fn work_says(work: &Work, cx: &App) -> Said {
    let replica = cx.replica();
    let stand = replica.stand_of_work(work);
    // An ended work keeps the state of its steps.
    let step = work.now().filter(|_| !work.is_done()).map(|step| (step.model.name.clone(), step.state));
    let thread = replica.threads.get(&work.thread);
    let line = match (stand, step) {
        (Stand::Yours, step) => match replica.next_decision(&work.thread) {
            Some(asked) => words::question_of(asked),
            None => match step {
                Some((name, StepState::Stopped)) => format!("{name} stopped"),
                Some((name, _)) => format!("{name} is ready to read"),
                None => asking(work, cx).map_or_else(|| "Merge the PR?".into(), |pull| review::reason(pull, cx)),
            },
        },
        (Stand::Working, step) => {
            let doing = thread.map(|thread| {
                let doing = || words::sentence(&words::doing(&thread.activity));
                crate::limits::back(thread, cx).unwrap_or_else(doing)
            });
            let doing = doing.unwrap_or_default();
            if doing.is_empty() { step.map(|(name, _)| name).unwrap_or_default() } else { doing }
        }
        (Stand::Paused, Some((name, _))) => format!("Paused before {name}"),
        (Stand::Paused, None) => "Paused".into(),
        (Stand::Others, _) => {
            steps::pull_of(work, cx).map_or_else(|| "The PR waits for its merge".into(), steps::pull_line)
        }
        (Stand::Later, _) => "Approved, the merge is for later".into(),
        _ if work.is_left() => "You ended the work".into(),
        _ if pulls_of(work, cx).next().is_none() => "The work ended without a PR".into(),
        _ => "The work is over".into(),
    };
    Said { line, works: stand == Stand::Working, waits: stand == Stand::Yours }
}

/// How many steps, in few words.
pub fn steps_of(steps: &[PlannedStep]) -> String {
    match steps {
        [] => "No step yet".into(),
        [first, ..] if first.model.gives == protocol::Gives::Steps => "Claude chooses the steps".into(),
        steps => words::count(steps.len(), "step"),
    }
}

/// The steps in few words: how many, and how many times they wait for the user.
pub fn count_of(steps: &[PlannedStep]) -> String {
    let stops = match steps.iter().filter(|step| step.model.stop).count() {
        0 => "never stops for you".to_string(),
        1 => "stops once for you".into(),
        times => format!("stops {times} times for you"),
    };
    match steps {
        [first, ..] if first.model.gives != protocol::Gives::Steps => format!("{}, {stops}", steps_of(steps)),
        steps => steps_of(steps),
    }
}

/// The name of a person on a ticket.
pub fn name_of(person: Option<&Person>, mine: bool) -> SharedString {
    match person {
        Some(_) if mine => "You".into(),
        Some(person) => person.name.clone().into(),
        None => "Nobody".into(),
    }
}

/// Writes one field in the tracker. The message at the bottom right takes it back.
pub fn change(ticket: &Ticket, edit: TicketEdit, window: &mut Window, cx: &mut App) {
    let (said, back) = match &edit {
        TicketEdit::Move { to, .. } => {
            let back = move_to(ticket.status.clone());
            (format!("{} is now “{}”", ticket.key, to.to.name), TicketEdit::Move { to: back, resolution: None })
        }
        TicketEdit::Owner(owner) => {
            (format!("Owner: {}", name_of(owner.as_ref(), false)), TicketEdit::Owner(ticket.owner.clone()))
        }
        TicketEdit::Assignee(person) => {
            let mine = person.is_some() && person.as_ref() == cx.replica().tracker_account();
            (format!("Assignee: {}", name_of(person.as_ref(), mine)), TicketEdit::Assignee(ticket.assignee.clone()))
        }
    };
    let command = |edit| Command::EditTicket { ticket: ticket.id.clone(), edit };
    cx.command(command(edit));
    go::tell(said, Some(("Undo", go::Then::send(command(back)))), window, cx);
}

/// The engine finds the way to the status, because the tracker gives it only from the status before.
fn move_to(status: TicketStatus) -> TicketMove {
    TicketMove { id: String::new(), to: status, resolutions: Vec::new() }
}

/// What the user chose before the start.
pub struct Start {
    pub ticket: TicketId,
    pub workspace: WorkspaceId,
    pub repos: Vec<RepoId>,
    pub note: String,
    pub steps: Vec<PlannedStep>,
}

/// Starts the work, then gives the ticket to the user. The engine says no when Claude works on it already.
pub fn start(start: Start, cx: &mut App) -> Task<Result<(), Refusal>> {
    let Start { ticket, workspace, repos, note, steps } = start;
    let is_free = cx.replica().tickets.get(&ticket).is_some_and(|ticket| !ticket.mine);
    let me = cx.replica().tracker_account().cloned().filter(|_| is_free);
    let take = me.map(|me| Command::EditTicket { ticket: ticket.clone(), edit: TicketEdit::Assignee(Some(me)) });
    let work = WorkStart { id: WorkId::new(), ticket, workspace, repos, note, steps };
    let sent = cx.command_result(Command::StartWork(Box::new(work)));
    cx.spawn(async move |cx| {
        sent.await?;
        if let Some(take) = take {
            cx.update(|cx| cx.command(take));
        }
        Ok(())
    })
}

/// The ticket that a text names: the address of its page on `site`, or its key.
pub fn key_in(text: &str, site: Option<&str>) -> Option<String> {
    let text = text.trim();
    if is_link(text) {
        let is_here = site.is_none_or(|site| host(site) == host(text));
        return text.split(['/', '?', '=', '&', '#']).rev().find_map(key_of).filter(|_| is_here);
    }
    key_of(text)
}

fn host(link: &str) -> String {
    let address = link.split_once("://").map_or(link, |(_, address)| address);
    address.split(['/', '?', '#']).next().unwrap_or_default().to_lowercase()
}

pub fn is_link(text: &str) -> bool {
    text.starts_with("https://") || text.starts_with("http://")
}

fn key_of(word: &str) -> Option<String> {
    let (project, number) = word.split_once('-')?;
    let is_project = project.len() > 1
        && project.starts_with(|c: char| c.is_ascii_alphabetic())
        && project.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let is_number = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
    (is_project && is_number).then(|| word.to_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_and_a_key_name_a_ticket() {
        for text in
            ["https://tracker.test/browse/SHOP-12", "https://tracker.test/jira/x?selectedIssue=SHOP-12", "shop-12"]
        {
            assert_eq!(key_in(text, Some("https://Tracker.test/")).as_deref(), Some("SHOP-12"), "{text}");
        }
        for text in ["search of a page", "https://tracker.test/browse", "x-1", "shop-", "one-two"] {
            assert_eq!(key_in(text, None), None, "{text}");
        }
        assert_eq!(key_in("https://elsewhere.test/browse/SHOP-12", Some("https://tracker.test")), None);
    }

    #[test]
    fn the_steps_say_how_often_they_stop() {
        let step = |stop| PlannedStep {
            model: protocol::StepModel { stop, ..Default::default() },
            back: None,
            max: 0,
            workers: 0,
            notes: Vec::new(),
        };
        assert_eq!(count_of(&[]), "No step yet");
        assert_eq!(count_of(&[step(false)]), "1 step, never stops for you");
        assert_eq!(count_of(&[step(true), step(false)]), "2 steps, stops once for you");
        assert_eq!(count_of(&[step(true), step(true)]), "2 steps, stops 2 times for you");
    }
}
