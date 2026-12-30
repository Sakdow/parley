//! The pull request of a work: who reads it, and its merge.

use crate::{
    client::Ask as _,
    go::{self, Target},
    reviews::act,
    words,
};
use protocol::{CheckState, Command, EndHow, Gives, Pull, PullState, ReviewerState, SendState, Work, WorkStep};
use std::time::Duration;
use ui::prelude::*;

/// The colleagues that have their own button. The menu of the result has all of them.
const NAMED: usize = 2;

/// A line of the message box, in words only.
pub(super) fn lead_line(id: &'static str, text: impl Into<SharedString>) -> Banner {
    let text = text.into();
    Banner::new(id, text.clone()).name(text)
}

/// The pull request that a step opened: one that still waits, before those that ended.
pub fn of_step<'a>(step: &WorkStep, cx: &'a App) -> Option<&'a Pull> {
    let pulls = || step.shown().into_iter().flat_map(|result| &result.pulls);
    let known = || pulls().filter_map(|pull| cx.replica().pulls.get(pull));
    known().find(|pull| pull.is_open()).or_else(|| known().next())
}

pub fn of<'a>(work: &Work, cx: &'a App) -> Option<&'a Pull> {
    work.steps.iter().rev().find_map(|step| of_step(step, cx))
}

/// Where an open pull request is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stand {
    /// It cannot merge as it is.
    Blocked(String),
    /// A person asks for changes.
    Changes(String),
    Approved(String),
    /// These people have the request and did not read it.
    Asked(String),
    Nobody,
}

pub fn stand(pull: &Pull) -> Stand {
    let who = |state| {
        let people = pull.reviewers.iter().filter(move |one| one.state == state && !one.old);
        words::and(people.map(|one| act::name(&one.login)))
    };
    let checks = pull.checks.as_ref().and_then(|checks| checks.state);
    let (changes, approved, asked) =
        (who(ReviewerState::ChangesRequested), who(ReviewerState::Approved), who(ReviewerState::Asked));
    match () {
        () if pull.conflict => Stand::Blocked(format!("PR #{} conflicts with {}", pull.number, pull.base.branch)),
        () if pull.draft => Stand::Blocked(format!("PR #{} is a draft", pull.number)),
        () if checks == Some(CheckState::Failure) => Stand::Blocked(format!("A check of PR #{} failed", pull.number)),
        () if !changes.is_empty() => Stand::Changes(changes),
        () if !approved.is_empty() => Stand::Approved(approved),
        () if !asked.is_empty() => Stand::Asked(asked),
        () => Stand::Nobody,
    }
}

/// What an open pull request waits for, in one line.
pub fn line(pull: &Pull) -> String {
    let number = pull.number;
    match stand(pull) {
        Stand::Blocked(why) => why,
        Stand::Changes(who) => format!("{who} asks for changes on PR #{number}"),
        Stand::Approved(who) => format!("{who} approved PR #{number}"),
        Stand::Asked(who) => format!("{who} {} PR #{number}", if who.contains(" and ") { "read" } else { "reads" }),
        Stand::Nobody => format!("PR #{number} is open, nobody reads it"),
    }
}

/// What the work asks once the pull request is open, and why.
pub fn question(work: &Work, pull: &Pull) -> (String, String) {
    let number = pull.number;
    let checks = match pull.checks.as_ref().and_then(|checks| checks.state) {
        Some(CheckState::Success) => "The checks pass. ",
        Some(CheckState::Pending) => "The checks run. ",
        _ => "",
    };
    let is_read = work.steps.iter().any(|step| step.model.gives == Gives::Problems && step.shown().is_some());
    match stand(pull) {
        Stand::Nobody => {
            let why = if is_read { "Claude read the change, no colleague did." } else { "No colleague reads it yet." };
            (format!("Who reads PR #{number} before the merge?"), format!("{checks}{why}"))
        }
        Stand::Asked(who) => (format!("Merge PR #{number} now?"), format!("{checks}{who} did not read it yet.")),
        Stand::Approved(who) => (format!("Merge PR #{number}?"), format!("{checks}{who} approved it.")),
        Stand::Changes(_) | Stand::Blocked(_) => (line(pull), "It cannot merge as it is.".into()),
    }
}

/// The colleagues who can read it and did not get the request.
fn readers(pull: &Pull, cx: &App) -> Vec<String> {
    let known = cx.replica().readers_for(pull).into_iter();
    known.filter(|(login, asked)| !asked && !cx.replica().is_user(login)).map(|(login, _)| login).collect()
}

fn ask(pull: &Pull, login: &str) -> Command {
    Command::AskReviewer { pull: pull.id.clone(), login: login.into() }
}

fn merge(pull: &Pull) -> Command {
    Command::MergePull { pull: pull.id.clone() }
}

/// A button, and what it sends.
struct Act {
    id: SharedString,
    label: String,
    sends: Vec<Command>,
}

impl Act {
    fn new(id: impl Into<SharedString>, label: impl Into<String>, sends: Vec<Command>) -> Self {
        Self { id: id.into(), label: label.into(), sends }
    }

    fn button(self) -> Button {
        let sends = self.sends;
        Button::new(self.id, self.label).on_click(move |_, _, cx| {
            for command in sends.clone() {
                cx.command(command);
            }
        })
    }
}

/// The answers to the question, the usual one first.
fn answers(work: &Work, pull: &Pull, cx: &App) -> Vec<Act> {
    let go_on = Command::GoOn { work: work.id.clone(), note: String::new() };
    let is_last = work.planned().is_empty();
    let later = Act::new("go-on", if is_last { "Not yet" } else { "Go on" }, vec![go_on.clone()]);
    let now = Act::new("merge-now", "Merge now", vec![merge(pull)]);
    match stand(pull) {
        Stand::Blocked(_) | Stand::Changes(_) => vec![later],
        Stand::Approved(_) => vec![now, later],
        Stand::Asked(_) => vec![later, now],
        Stand::Nobody => {
            let asks = readers(pull, cx).into_iter().take(NAMED).map(|login| {
                let id = SharedString::from(format!("ask-{login}"));
                Act::new(id, format!("Ask {}", act::name(&login)), vec![ask(pull, &login), go_on.clone()])
            });
            asks.chain([now, later]).collect()
        }
    }
}

/// What the main key sends at this step.
pub fn usual(work: &Work, pull: &Pull, cx: &App) -> Vec<Command> {
    answers(work, pull, cx).into_iter().next().map(|act| act.sends).unwrap_or_default()
}

/// The buttons of the question. The usual answer is the last one, where the eye ends.
pub fn answer_buttons(work: &Work, pull: &Pull, cx: &App) -> Vec<Button> {
    let is_blocked = matches!(stand(pull), Stand::Blocked(_) | Stand::Changes(_));
    let mut acts = answers(work, pull, cx).into_iter().map(Act::button);
    let usual = acts.next().map(|button| button.primary().key("Ctrl Enter"));
    let mut buttons: Vec<Button> = acts.collect();
    buttons.reverse();
    buttons.extend(is_blocked.then(|| open(pull)));
    buttons.into_iter().chain(usual).collect()
}

fn open(pull: &Pull) -> Button {
    Button::new("open-pull", "Open in Reviews").on_click(go::go(Target::Review(pull.id.clone())))
}

/// The pull request on its way to its end, with the way back.
pub fn ending(pull: &Pull, cx: &App) -> Option<Banner> {
    let end = pull.review.end.as_ref()?;
    let c = cx.colors();
    let is_merge = end.how == EndHow::Merge;
    let text = match is_merge {
        true => format!("Merging into {}", pull.base.branch),
        false => format!("Closing PR #{}", pull.number),
    };
    let sends = |command: Command| move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(command.clone());
    let sign = icon(if is_merge { Icon::Merge } else { Icon::Close }).size(px(size::ICON)).text_color(c.text_soft);
    Some(match &end.state {
        SendState::Idle => return None,
        SendState::Sending => lead_line("pull-ends", text).mark(sign),
        SendState::Held { .. } => {
            let hold = Duration::from_secs(cx.replica().settings.review.hold_secs.into());
            let undo = Button::new("undo-merge", "Undo").on_click(sends(act::undo(pull)));
            lead_line("pull-ends", text).bare().leaves(hold).child(undo)
        }
        SendState::Failed { reason } => {
            let again = match end.how {
                EndHow::Merge => merge(pull),
                EndHow::Close => Command::ClosePull { pull: pull.id.clone() },
            };
            lead_line("pull-ends", act::end(pull, cx.now()).unwrap_or(text))
                .mark(icon(Icon::Close).size(px(size::ICON)).text_color(c.removed))
                .detail(reason.clone())
                .stacked()
                .child(Button::new("drop-merge", "Dismiss").quiet().on_click(sends(act::undo(pull))))
                .child(Button::new("retry-merge", "Retry").on_click(sends(again)))
        }
    })
}

/// The work is over and its pull request is still open.
pub fn waits(pull: &Pull, cx: &App) -> Banner {
    let banner = lead_line("work-over", line(pull)).mark(icon(Icon::Clock).size(px(size::ICON)));
    let now = Act::new("merge-now", "Merge now", vec![merge(pull)]).button();
    match stand(pull) {
        Stand::Blocked(_) | Stand::Changes(_) => banner.child(open(pull)),
        Stand::Approved(_) | Stand::Asked(_) => banner.child(now),
        Stand::Nobody => {
            let first = readers(pull, cx).into_iter().next().map(|login| {
                let id = SharedString::from(format!("ask-{login}"));
                Act::new(id, format!("Ask {}", act::name(&login)), vec![ask(pull, &login)]).button()
            });
            banner.children(first).child(now)
        }
    }
}

/// `Merged into main, 14:12`
pub fn merged(pull: &Pull, cx: &App) -> Option<String> {
    let is_merged = pull.state == PullState::Merged;
    let at = pull.closed_at.map(|at| words::time(at, cx.zone()));
    is_merged.then(|| words::join([format!("Merged into {}", pull.base.branch)].into_iter().chain(at)))
}

/// What a row of a menu does.
pub type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The people that the user can ask to read it.
pub fn reader_menu(pull: &Pull, focus: &FocusHandle, ask_one: impl Fn(String) -> Press, cx: &App) -> Menu {
    let people = cx.replica().readers_for(pull);
    let menu = Menu::new("readers").width(220.).title("Who reads it").keyboard(focus);
    if people.is_empty() {
        return menu.footer(result_note("No colleague known on this repo yet.", cx));
    }
    people.into_iter().fold(menu, |menu, (login, asked)| {
        let detail = if asked { "Asked already" } else { "Gets the request in Gitea" };
        menu.item(act::name(&login), ask_one(login)).detail(detail).checked(asked)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Reviewer, fixtures::pull};

    fn with(people: &[(&str, ReviewerState)]) -> Pull {
        let one = |(login, state): &(&str, ReviewerState)| Reviewer {
            login: (*login).into(),
            state: *state,
            at: None,
            old: false,
        };
        Pull { conflict: false, draft: false, checks: None, reviewers: people.iter().map(one).collect(), ..pull("p") }
    }

    #[test]
    fn the_line_says_who_reads_the_pull_request() {
        let number = with(&[]).number;
        let says = |people: &[(&str, ReviewerState)]| line(&with(people)).replace(&format!("#{number}"), "#1");
        assert_eq!(says(&[]), "PR #1 is open, nobody reads it");
        assert_eq!(says(&[("wren", ReviewerState::Asked)]), "Wren reads PR #1");
        assert_eq!(
            says(&[("wren", ReviewerState::Asked), ("heron", ReviewerState::Asked)]),
            "Wren and Heron read PR #1"
        );
        assert_eq!(says(&[("wren", ReviewerState::Asked), ("heron", ReviewerState::Approved)]), "Heron approved PR #1");
        let blocked = Pull { conflict: true, ..with(&[("heron", ReviewerState::Approved)]) };
        assert!(matches!(stand(&blocked), Stand::Blocked(_)));
    }
}
