//! The head of the message box: where Claude is in the work, what it waits for, and the button that goes on.

use super::{StepsView, Tab, again, pull, pull::lead_line, say};
use crate::{agents::lead_face, client::Ask as _, limits, team, words};
use protocol::{Activity, Command, Gives, StepState, Thread, ThreadStatus, Work, WorkStep};
use ui::{pixel::placed, prelude::*};

/// What the work asks at a step that waits.
struct Asks {
    title: String,
    detail: String,
}

impl StepsView {
    pub(super) fn lead(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // The message at the bottom of the window says where Claude goes back, and takes it back.
        if again::soon(&self.work, cx).is_some() {
            return None;
        }
        let work = self.shown(cx)?.clone();
        let ending = pull::of(&work, cx).and_then(|pull| pull::ending(pull, cx));
        if let Some(ending) = ending {
            return Some(ending.into_any_element());
        }
        let step = self.at(cx).cloned();
        let now = work.now().cloned();
        if work.is_done() {
            return Some(self.over(&work, step.as_ref(), cx));
        }
        let now = now?;
        let is_here = self.whole || step.as_ref().is_some_and(|step| step.key == now.key);
        if !is_here {
            return Some(self.elsewhere(&work, step.as_ref(), &now, cx));
        }
        match now.state {
            StepState::Running => Some(self.works(&work, &now, cx)),
            StepState::Asks => Some(self.asks(&work, &now, cx)),
            StepState::Stopped => Some(self.stopped(&now, cx)),
            _ => Some(self.held(&now, cx)),
        }
    }

    /// The main button of the message box. The user reaches it with a key.
    pub(super) fn accept(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(work) = self.shown(cx) else { return false };
        let Some(now) = work.now().filter(|_| !work.is_done() && again::soon(&self.work, cx).is_none()) else {
            return false;
        };
        let is_here = self.whole || self.at(cx).is_some_and(|at| at.key == now.key);
        if !is_here || cx.replica().next_decision(&work.thread).is_some() {
            return false;
        }
        let opened = pull::of_step(now, cx).filter(|pull| pull.is_open());
        let commands = match (now.state, opened) {
            (StepState::Asks, Some(pull)) if pull.review.end.is_some() => return false,
            (StepState::Asks, Some(pull)) => pull::usual(work, pull, cx),
            (StepState::Asks, None) => vec![Command::GoOn { work: work.id.clone(), note: String::new() }],
            (StepState::Stopped, _) => vec![Command::Resume { thread: work.thread.clone() }],
            _ => return false,
        };
        for command in commands {
            cx.command(command);
        }
        true
    }

    fn redo_button(&self, step: &WorkStep, cx: &mut Context<Self>) -> Button {
        let key = step.key.clone();
        Button::new("step-again", "Do it again")
            .quiet()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.redo_soon(&key, window, cx)))
    }

    fn elsewhere(&self, work: &Work, step: Option<&WorkStep>, now: &WorkStep, cx: &mut Context<Self>) -> AnyElement {
        let name = say::name(&now.model.name);
        let has_question = cx.replica().next_decision(&work.thread).is_some();
        let back = limits::back_of(Some(&work.thread), cx);
        let (mark, text) = match now.state {
            StepState::Stopped if back.is_some() => (Some(held()), back.unwrap_or_default()),
            StepState::Asks | StepState::Stopped => (None, format!("{name} waits for you")),
            _ if has_question => (None, format!("{name} waits for you")),
            StepState::Running => (Some(waves()), format!("Claude is at {name} now")),
            _ => (Some(pause()), format!("Paused before {name}")),
        };
        let go = cx.listener(|this, _: &ClickEvent, window, cx| this.go_to_now(window, cx));
        let again = step.filter(|step| step.runs > 0).map(|step| self.redo_button(step, cx));
        let banner = lead_line("step-away", text)
            .children(again)
            .child(Button::new("go-to-now", format!("Go to {name}")).on_click(go));
        match mark {
            Some(mark) => banner.mark(mark),
            None => banner,
        }
        .into_any_element()
    }

    fn works(&self, work: &Work, now: &WorkStep, cx: &mut Context<Self>) -> AnyElement {
        let (id, paused) = (work.id.clone(), work.paused);
        let turn = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            cx.command(Command::PauseWork { work: id.clone(), on: !paused });
        };
        let clock =
            now.started_at.map(|started| Clock::new("step-clock", move |cx| words::brief(cx.now().since(started))));
        let tip = if paused { "Claude goes on after this step" } else { "Claude ends this step, then waits" };
        let button = PauseButton::new("pause-work", paused).tip(tip).on_click(turn);
        let mark = placed(lead_face(&work.thread), waves());
        let banner = lead_line("step-works", does(work, cx)).mark(mark);
        let banner = if paused { banner.detail("Pauses after this step") } else { banner };
        banner.children(clock).child(button).into_any_element()
    }

    fn asks(&self, work: &Work, now: &WorkStep, cx: &mut Context<Self>) -> AnyElement {
        let asks = asks(work, now, cx);
        let banner = lead_line("step-asks", asks.title).detail(asks.detail).stacked();
        if let Some(pull) = pull::of_step(now, cx).filter(|pull| pull.is_open()) {
            return banner.children(pull::answer_buttons(work, pull, cx)).into_any_element();
        }
        let id = work.id.clone();
        let go_on = Button::new("go-on", if is_last(work) { "Finish" } else { "Go on" })
            .primary()
            .key("Ctrl Enter")
            .on_click(move |_, _, cx| cx.command(Command::GoOn { work: id.clone(), note: String::new() }));
        banner.child(self.redo_button(now, cx)).child(go_on).into_any_element()
    }

    fn stopped(&self, now: &WorkStep, cx: &mut Context<Self>) -> AnyElement {
        let work = self.work.clone();
        let skip = Button::new("skip-step", "Skip it")
            .quiet()
            .on_click(move |_, _, cx| cx.command(Command::GoOn { work: work.clone(), note: String::new() }));
        let thread = self.id.clone();
        let goes_on = cx.replica().threads.get(&thread).and_then(Thread::goes_on);
        if let Some(at) = goes_on {
            let stop = Button::new("stop-waiting", "Stop waiting")
                .quiet()
                .on_click(move |_, _, cx| cx.command(Command::Stop { thread: thread.clone() }));
            return lead_line("step-limited", limits::goes_on(at, cx)).mark(held()).child(stop).into_any_element();
        }
        let failed = cx.replica().threads.get(&thread).and_then(|thread| match &thread.status {
            ThreadStatus::Failed { reason } => Some(reason.clone()),
            _ => None,
        });
        let resume = Button::new("resume-step", "Continue")
            .primary()
            .key("Ctrl Enter")
            .on_click(move |_, _, cx| cx.command(Command::Resume { thread: thread.clone() }));
        lead_line("step-stopped", format!("{} did not end", say::name(&now.model.name)))
            .detail(failed.unwrap_or_else(|| "Claude stopped before its result.".into()))
            .stacked()
            .child(skip)
            .child(resume)
            .into_any_element()
    }

    /// The user paused the work and no step runs.
    fn held(&self, now: &WorkStep, cx: &mut Context<Self>) -> AnyElement {
        let work = self.work.clone();
        let name = say::name(&now.model.name);
        let text = match self.shown(cx).is_some_and(|work| work.paused) {
            true => format!("Paused before {name}"),
            false => format!("{name} starts soon"),
        };
        lead_line("step-held", text)
            .mark(pause())
            .child(
                Button::new("resume-work", "Resume")
                    .on_click(move |_, _, cx| cx.command(Command::PauseWork { work: work.clone(), on: false })),
            )
            .into_any_element()
    }

    fn over(&self, work: &Work, step: Option<&WorkStep>, cx: &mut Context<Self>) -> AnyElement {
        let zone = cx.zone();
        let time = |at| words::time(at, zone);
        let ended = work.ended_at.map(time).unwrap_or_default();
        if work.is_left() {
            let id = work.id.clone();
            let back = Button::new("reopen-work", "Reopen")
                .on_click(move |_, _, cx| cx.command(Command::PauseWork { work: id.clone(), on: false }));
            let banner = lead_line("work-over", format!("You ended the work at {ended}"));
            return banner.mark(icon(Icon::Stop).size(px(size::ICON_SMALL))).child(back).into_any_element();
        }
        let opened = pull::of(work, cx);
        if let Some(pull) = opened.filter(|pull| pull.is_open()) {
            return pull::waits(pull, cx).into_any_element();
        }
        let done = icon(Icon::Check).size(px(size::ICON)).text_color(cx.colors().added);
        let text = opened.and_then(|pull| pull::merged(pull, cx)).unwrap_or_else(|| format!("Finished at {ended}"));
        let banner = lead_line("work-over", text).mark(done);
        let again = step.filter(|step| step.runs > 0 && self.picked != Some(Tab::Ticket) && self.picked.is_some());
        banner.children(again.map(|step| self.redo_button(step, cx))).into_any_element()
    }
}

/// What Claude does now. While Claude only waits for a subagent, the task of the subagent says more.
fn does(work: &Work, cx: &App) -> String {
    let replica = cx.replica();
    let Some(thread) = replica.threads.get(&work.thread) else { return "Works".into() };
    let agents =
        replica.open.get(&work.thread).filter(|_| matches!(thread.activity, Activity::Quiet | Activity::Thinking));
    let agents = agents.map(team::of).unwrap_or_default();
    let agent = agents.iter().rfind(|agent| agent.state() == AgentState::Working);
    agent.map_or_else(|| words::sentence(&words::doing(&thread.activity)), team::Agent::name)
}

fn waves() -> AnyElement {
    Waves::new().size(size::ICON).into_any_element()
}

fn held() -> AnyElement {
    Waves::new().size(size::ICON).held(true).into_any_element()
}

fn pause() -> AnyElement {
    icon(Icon::Pause).size(px(size::ICON_SMALL)).into_any_element()
}

/// What the work asks at a step that waits, in one line.
pub fn question(work: &Work, step: &WorkStep, cx: &App) -> String {
    asks(work, step, cx).title
}

/// No other step has to run. A step before the change of an earlier one runs again.
fn is_last(work: &Work) -> bool {
    !work.steps.iter().any(|step| matches!(step.state, StepState::Waiting | StepState::Stale))
}

fn asks(work: &Work, step: &WorkStep, cx: &App) -> Asks {
    let name = say::name(&step.model.name);
    let result = step.shown().cloned().unwrap_or_default();
    let open: Vec<_> = result.problems.iter().filter(|problem| problem.blocks && !problem.fixed).collect();
    let failed: Vec<_> = result.tests.iter().filter(|test| !test.passes).collect();
    let (title, detail) = match (step.model.gives, open.as_slice(), failed.as_slice()) {
        (Gives::Pulls, [first, ..], _) => ("The PR did not open".into(), first.title.clone()),
        (_, [first, ..], _) => {
            let count = words::count(open.len(), "problem");
            (format!("Go on with {count}?"), first.title.clone())
        }
        (_, _, [first, ..]) => {
            let count = words::count(failed.len(), "failed test");
            (format!("Go on with {count}?"), first.name.clone())
        }
        (Gives::Plan, ..) => {
            ("Go on with this plan?".into(), "Comment on a line, or write below what must change.".into())
        }
        (Gives::Pulls, ..) => match pull::of_step(step, cx) {
            Some(pull) => pull::question(work, pull),
            None if is_last(work) => ("Finish without a PR?".into(), result.summary.clone()),
            None => ("Go on without a PR?".into(), result.summary.clone()),
        },
        _ if is_last(work) => (format!("Finish after {name}?"), "The result is beside.".into()),
        _ => (format!("Go on after {name}?"), "The result is beside.".into()),
    };
    Asks { title, detail }
}
