//! The reading of Claude: what it does now, what it did, and the card that starts a pass.

use super::{Launch, PullPanel, View, launch::Left};
use crate::{client::Ask as _, go::LaunchReview, keys, reviews::act, words};
use protocol::{Command, Pass, PassLine, Pull, PullState, ReviewPhase, ReviewStand, ToolVerb};
use ui::prelude::*;

/// The key of a line that opens, for the comments of Claude.
const WROTE: usize = 99;

/// `Read 14 files`, or `Reads 14 files` while it goes on.
fn did(line: &PassLine) -> Option<String> {
    let count = line.targets.len().max(1);
    let (did, does, what) = match line.verb {
        ToolVerb::Read => ("Read", "Reads", "file"),
        ToolVerb::Edit | ToolVerb::Write => ("Changed", "Changes", "file"),
        ToolVerb::Run => ("Ran", "Runs", "command"),
        ToolVerb::Search => ("Did", "Does", "search"),
        ToolVerb::Fetch => ("Opened", "Opens", "page"),
        ToolVerb::Skill => ("Used", "Uses", "skill"),
        ToolVerb::Agent => ("Started", "Starts", "agent"),
        ToolVerb::Server => ("Asked", "Asks", "server"),
        ToolVerb::Plan | ToolVerb::App | ToolVerb::Other => return None,
    };
    let verb = if line.goes_on { does } else { did };
    Some(format!("{verb} {}", words::count(count, what)))
}

impl PullPanel {
    fn needs_launch(&self, cx: &App) -> bool {
        self.stand(cx).is_some_and(|stand| {
            let is_free = !matches!(stand.phase, ReviewPhase::Reading | ReviewPhase::Leaving);
            self.view == View::Read && is_free && (self.again || !stand.is_read && !stand.is_over)
        })
    }

    /// Makes the card that starts a pass when the tab needs it. The words of the user stay in it.
    pub(super) fn make_launch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.launch.is_some() || !self.needs_launch(cx) {
            return;
        }
        let launch = Launch::new(self.pull.clone(), super::workspace_of(&self.pull, cx), window, cx);
        cx.subscribe_in(&launch, window, |this: &mut Self, _, left: &Left, window, cx| {
            this.again = false;
            this.launch = None;
            if left.started {
                this.focus.focus(window, cx);
            }
            cx.notify();
        })
        .detach();
        self.launch = Some(launch);
    }

    /// Opens the card of a new pass. `fresh` drops the last review.
    pub fn launch_again(&mut self, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.stand(cx).is_none_or(|stand| matches!(stand.phase, ReviewPhase::Reading | ReviewPhase::Leaving)) {
            return self.visit(View::Read, window, cx);
        }
        self.again = true;
        self.open(View::Read, window, cx);
        if let Some(launch) = self.launch.clone() {
            launch.update(cx, |launch, cx| launch.set_fresh(fresh, cx));
            launch.focus_handle(cx).focus(window, cx);
        }
    }

    /// The user writes the review without Claude.
    pub fn write_alone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visit(View::Send, window, cx);
    }

    /// What Claude did, for a link from the conversation.
    pub fn show_reading(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.visit(View::Read, window, cx);
    }

    fn launch_with_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.launch_again(false, window, cx);
        if let Some(launch) = &self.launch {
            launch.update(cx, |launch, cx| launch.show_options(cx));
        }
    }

    pub(super) fn options_button(&self, cx: &mut Context<Self>) -> Button {
        let options = cx.listener(|this, _: &ClickEvent, window, cx| this.launch_with_options(window, cx));
        Button::new("review-options", "With options").on_click(options)
    }

    /// Claude reads it at once. Without a workspace, the card says what is missing.
    pub(super) fn start_button(&self, cx: &mut Context<Self>) -> Button {
        let start = cx.listener(|this, _: &ClickEvent, window, cx| match act::launch(&this.pull, cx) {
            Some(answer) => {
                answer.detach();
                this.visit(View::Read, window, cx);
            }
            None => this.launch_again(false, window, cx),
        });
        Button::new("start-review", "Start review").on_click(start)
    }

    pub(super) fn read_body(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let Some(stand) = self.stand(cx) else { return gpui_kit::Empty.into_any_element() };
        let mut parts: Vec<AnyElement> = self.track(pull, cx).into_iter().collect();
        if stand.phase == ReviewPhase::Reading {
            parts.push(self.running(pull, cx));
        } else if let Some(launch) = self.launch.clone().filter(|_| self.needs_launch(cx)) {
            parts.push(launch.into_any_element());
        } else if stand.is_read {
            parts.extend(self.reading_of(pull, &stand, cx));
        } else if stand.is_over {
            parts.push(self.nobody_read(pull, cx));
        }
        round_page("review-read", parts)
    }

    fn nobody_read(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let title = if pull.state == PullState::Merged { "It is merged already" } else { "It is closed" };
        let read = cx.listener(|this, _: &ClickEvent, window, cx| this.launch_again(false, window, cx));
        let read = Button::new("read-anyway", "Read it anyway").on_click(read);
        round_nothing("not-read", false, title, "Claude did not read this PR.", [read.into_any_element()], cx)
    }

    fn running(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let pass = cx.replica().pass_of(pull);
        let since = pass.as_ref().map(|pass| words::brief(words::between(pass.started_at, cx.now())));
        let stop = pull.review.thread.clone().map(|thread| {
            Button::new("stop-review", "Stop")
                .on_click(move |_, _, cx| cx.command(Command::Stop { thread: thread.clone() }))
        });
        let steps = pass.iter().flat_map(|pass| &pass.did);
        let steps: Vec<(SharedString, bool)> =
            steps.filter_map(|line| Some((did(line)?.into(), line.goes_on))).collect();
        let card = RoundCard::new("review-runs", "Claude reads it").works(since.unwrap_or_default());
        let card = match stop {
            Some(stop) => card.action(stop),
            None => card,
        };
        card.children((!steps.is_empty()).then(|| round_steps(steps, cx)))
            .child(round_note("You can go. Nothing goes to Gitea before you send.", cx))
            .into_any_element()
    }

    /// What Claude checked, what holds, what it did not run and what it did.
    fn reading_of(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let review = &pull.review;
        let mut parts = Vec::new();
        let intent = review.intent.trim();
        if !intent.is_empty() || !review.focus.trim().is_empty() {
            let intent = (!intent.is_empty()).then(|| round_text(intent.to_string(), cx).strong());
            let focus = review.focus.trim();
            let focus = (!focus.is_empty()).then(|| round_quiet(format!("Look first at {focus}"), cx));
            let asked = plain_lines(Vec::new(), intent.into_iter().chain(focus));
            parts.push(round_part("What you asked", asked, cx).into_any_element());
        }
        if let Some(end) = &review.conclusion {
            if stand.phase == ReviewPhase::Sent && !end.reason.trim().is_empty() {
                parts.push(round_part("What it says", round_text(end.reason.clone(), cx), cx).into_any_element());
            }
            if !end.holds.is_empty() {
                let holds = end.holds.iter().map(|text| round_check(words::sentence(text), false, cx));
                parts.push(round_part("What holds", plain_lines(Vec::new(), holds), cx).into_any_element());
            }
            if !end.not_run.is_empty() {
                let not_run = end.not_run.iter().map(|text| round_item(words::sentence(text), cx));
                parts.push(round_part("What it did not run", plain_lines(Vec::new(), not_run), cx).into_any_element());
            }
        }
        let pass = cx.replica().pass_of(pull);
        let log = self.log(pull, pass.as_ref(), cx);
        if !log.is_empty() {
            parts.push(round_part("What it did", plain_lines(Vec::new(), log), cx).into_any_element());
        }
        parts.push(self.read_at(pull, stand, cx));
        parts
    }

    fn log(&self, pull: &Pull, pass: Option<&Pass>, cx: &mut Context<Self>) -> Vec<Div> {
        let mut log: Vec<(usize, String, Vec<SharedString>, bool)> = Vec::new();
        for (index, line) in pass.iter().flat_map(|pass| &pass.did).enumerate() {
            if let Some(name) = did(line) {
                log.push((index, name, line.targets.iter().cloned().map(SharedString::from).collect(), true));
            }
        }
        let wrote = cx.replica().messages_by_weight(&pull.id).into_iter().filter(|one| one.original.is_some());
        let wrote: Vec<SharedString> = wrote.map(|message| message.title.clone().into()).collect();
        if !wrote.is_empty() {
            log.push((WROTE, format!("Wrote {}", words::count(wrote.len(), "comment")), wrote, false));
        }
        let line = |(key, name, lines, is_code): (usize, String, Vec<SharedString>, bool)| {
            let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.unfolded.remove(&key) {
                    this.unfolded.insert(key);
                }
                cx.notify();
            });
            round_fold(("did", key), name, self.unfolded.contains(&key), lines, is_code, toggle, cx)
        };
        log.into_iter().map(line).collect()
    }

    /// When Claude read it, and the way to a new pass.
    fn read_at(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> AnyElement {
        let at = pull.review.conclusion.as_ref().map(|end| end.at);
        let at = at.map(|at| format!("Read {}", words::ago(cx.now(), at, cx.zone()))).unwrap_or_default();
        let again = (!stand.is_over).then(|| {
            Button::new("review-again", "Review again")
                .key(keys::of::<LaunchReview>(cx))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.launch_again(false, window, cx)))
        });
        round_end(at, again, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn a_pass_says_what_it_did_and_what_it_does() {
        let line = |verb, count: usize, goes_on| {
            let targets = (0..count).map(|at| at.to_string()).collect();
            did(&PassLine { verb, targets, goes_on })
        };
        assert_eq!(line(ToolVerb::Read, 14, false).as_deref(), Some("Read 14 files"));
        assert_eq!(line(ToolVerb::Run, 1, true).as_deref(), Some("Runs 1 command"));
        assert_eq!(line(ToolVerb::App, 3, false), None);
    }
}
