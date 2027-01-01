//! The tab of the pull request itself: what it waits for, its description, the discussion and its facts.

use super::{PullPanel, Shown, View};
use crate::{
    client::Ask as _,
    go::{self, Target, Then},
    reviews::{act, say},
    words,
};
use protocol::{
    Check, CheckState, Command, EndHow, MessageState, Pull, PullNeed, PullState, ReviewPhase, ReviewStand, Reviewer,
    ReviewerState, SendState, Verdict,
};
use ui::prelude::*;

/// After this time without a change, a draft is quiet.
const QUIET: u64 = 14 * 24 * 3600;
const CUT: &str = "Claude did not finish its reading.";

pub fn check_mark(state: CheckState, cx: &App) -> (Icon, Hsla) {
    let c = cx.colors();
    match state {
        CheckState::Failure => (Icon::Halt, c.removed),
        CheckState::Pending => (Icon::Clock, c.text_faint),
        CheckState::Warning => (Icon::Warning, c.text_soft),
        CheckState::Success => (Icon::Check, c.added),
        CheckState::Skipped => (Icon::StepOver, c.text_faint),
    }
}

impl PullPanel {
    pub(super) fn about(&mut self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let now = self.now(pull, cx).map(|card| subject_now(card).into_any_element());
        let text = match pull.body.trim() {
            "" => round_quiet("No description.", cx).into_any_element(),
            body => {
                let body = subject_text(markdown_message("pull-body-text", body.to_string(), cx), cx);
                body.id("pull-body").test_support().into_any_element()
            }
        };
        let doc = plain_rows(now.into_iter().chain([
            text,
            self.commits.clone().into_any_element(),
            self.talks.clone().into_any_element(),
        ]));
        let facts = self.facts(pull, cx);
        tab_page("pull-about", subject_body(doc, facts))
    }

    /// The one card at the top: what the pull request waits for, and the way to do it.
    fn now(&self, pull: &Pull, cx: &mut Context<Self>) -> Option<NowCard> {
        let stand = self.stand(cx)?;
        if let Some(card) = self.ending(pull, cx) {
            return Some(card);
        }
        let watch = |this: &Self, cx: &mut Context<Self>| this.go_button("watch-review", "Watch", View::Read, cx);
        match stand.phase {
            ReviewPhase::Reading => {
                let detail = match pull.mine {
                    true => "Your colleagues see nothing of it.",
                    false => "Nothing goes to Gitea before you send.",
                };
                let card = NowCard::new("pull-now", "Claude reads it").works().detail(detail);
                Some(card.child(watch(self, cx)))
            }
            ReviewPhase::Leaving => Some(self.leaving(pull, cx)),
            ReviewPhase::Choosing => Some(self.ready(pull, &stand, cx)),
            _ if pull.mine => Some(self.mine(pull, cx)),
            ReviewPhase::Sent => self.sent(pull, &stand, cx),
            ReviewPhase::New if stand.is_over => None,
            ReviewPhase::New => Some(self.arrived(pull, cx)),
        }
    }

    /// The merge or the close that the user asked for.
    fn ending(&self, pull: &Pull, cx: &mut Context<Self>) -> Option<NowCard> {
        let end = pull.review.end.as_ref()?;
        let title = act::end(pull, cx.now())?;
        let id = pull.id.clone();
        let undo = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            cx.command(Command::CancelEnd { pull: id.clone() });
        };
        let card = NowCard::new("pull-now", title);
        Some(match &end.state {
            SendState::Held { .. } => card.child(Button::new("cancel-end", "Undo").on_click(undo)),
            SendState::Failed { reason } => {
                let id = pull.id.clone();
                let again = match end.how {
                    EndHow::Merge => Command::MergePull { pull: id },
                    EndHow::Close => Command::ClosePull { pull: id },
                };
                card.fails()
                    .detail(reason.clone())
                    .child(Button::new("drop-end", "Dismiss").quiet().on_click(undo))
                    .child(Button::new("retry-end", "Retry").on_click(move |_, _, cx| cx.command(again.clone())))
            }
            SendState::Idle | SendState::Sending => card,
        })
    }

    fn leaving(&self, pull: &Pull, cx: &mut Context<Self>) -> NowCard {
        if pull.review.send == SendState::Sending {
            return NowCard::new("pull-now", "Your review goes to Gitea");
        }
        let undo = Command::CancelSend { pull: pull.id.clone() };
        let undo = Button::new("cancel-send", "Undo").on_click(move |_, _, cx| cx.command(undo.clone()));
        NowCard::new("pull-now", format!("Your review leaves in {} s", self.seconds(cx))).child(undo)
    }

    fn ready(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> NowCard {
        let round = &stand.round;
        let safe = "Nothing goes to Gitea before you send.";
        let is_cut = cx.replica().is_cut(pull);
        if let SendState::Failed { reason } = &pull.review.send {
            let card = NowCard::new("pull-now", "Your review did not leave").fails().detail(reason.clone());
            return card.child(self.check_button(cx));
        }
        if round.unread > 0 {
            let read = cx.listener(|this, _: &ClickEvent, window, cx| this.read_comments(window, cx));
            let count = words::count(round.ready(), "comment");
            let reason = pull.review.conclusion.as_ref().map(|end| end.reason.clone()).unwrap_or_default();
            let detail = match reason.trim() {
                _ if is_cut => CUT.into(),
                "" => safe.into(),
                _ => reason,
            };
            let card = NowCard::new("pull-now", format!("Claude proposes {count}")).asks(true).detail(detail);
            return card.child(Button::new("read-them", "Read them").primary().on_click(read));
        }
        let title = match round.goes {
            0 => act::nothing_goes(pull, round).unwrap_or_else(|| "Claude found nothing to say".into()),
            goes => format!("{} ready to send", words::count(goes, "comment")),
        };
        let asks = cx.replica().asks(pull);
        let reason = pull.review.conclusion.as_ref().map(|end| end.reason.clone()).unwrap_or_default();
        let detail = match () {
            () if is_cut => CUT.into(),
            () if round.goes == 0 && !reason.is_empty() => reason,
            () => safe.to_string(),
        };
        let card = NowCard::new("pull-now", title).asks(asks).detail(detail);
        let again = (is_cut && pull.is_open()).then(|| self.start_button(cx));
        // The comments of the others wait also while the user writes one.
        let address = (pull.is_open() && pull.waits_author()).then(|| self.address_button(cx));
        card.children(again).children(address).child(self.check_button(cx))
    }

    fn address_button(&self, cx: &mut Context<Self>) -> Button {
        let address = cx.listener(|this, _: &ClickEvent, window, cx| this.address(window, cx));
        Button::new("address", "Address").busy(self.addressing).on_click(address)
    }

    fn sent(&self, pull: &Pull, stand: &ReviewStand, cx: &mut Context<Self>) -> Option<NowCard> {
        if stand.is_over {
            return None;
        }
        if pull.remarks > 0 {
            let title = format!("{} answered you", act::name(&pull.author));
            let detail = "Reply under the comment. It goes to Gitea at once.";
            return Some(NowCard::new("pull-now", title).asks(true).detail(detail));
        }
        let (mark, tone) = match pull.review.verdict {
            Verdict::Approve => (Icon::Check, Tone::Good),
            Verdict::Comment => (Icon::Message, Tone::Text),
            Verdict::RequestChanges => (Icon::Halt, Tone::Bad),
        };
        let is_last =
            |state: &MessageState| matches!(state, MessageState::Sent { at, .. } if Some(*at) == pull.review.sent_at);
        let count = self.messages(cx).iter().filter(|message| is_last(&message.state)).count();
        let when = pull.review.sent_at.map(|at| words::sentence(&words::ago(cx.now(), at, cx.zone())));
        let count = (count > 0).then(|| format!("with {}", words::count(count, "comment")));
        let detail = words::join(when.into_iter().chain(count));
        let card = NowCard::new("pull-now", act::verdict_said(pull.review.verdict)).icon(mark, tone).detail(detail);
        Some(card.child(self.go_button("see-review", "See it", View::Send, cx)))
    }

    /// A pull request that nobody read here.
    fn arrived(&self, pull: &Pull, cx: &mut Context<Self>) -> NowCard {
        let quiet = cx.now().since(pull.updated_at).as_secs() >= QUIET;
        let title = match (pull.draft, pull.requested) {
            (true, _) if quiet => format!("A draft, quiet for {}", say::age(cx.now(), pull.updated_at)),
            (true, _) => "It is still a draft".into(),
            (false, true) => format!("{} asked for your review", act::name(&pull.author)),
            (false, false) => "Nobody asked you to read it".into(),
        };
        let asks = pull.requested && !pull.draft;
        let start = self.start_button(cx);
        NowCard::new("pull-now", title)
            .asks(asks)
            .detail(if cx.replica().is_cut(pull) { CUT } else { "Claude can read it first and propose comments." })
            .child(self.options_button(cx))
            .child(if asks { start.primary() } else { start })
    }

    /// The user is the author: who holds it, and what the user can do.
    fn mine(&self, pull: &Pull, cx: &mut Context<Self>) -> NowCard {
        let replica = cx.replica();
        let work = pull.review.joined.clone().filter(|thread| replica.threads.contains_key(thread));
        let open =
            work.map(|thread| Button::new("open-work", "Open the work").on_click(go::go(Target::Thread(thread))));
        let when = |at| words::sentence(&words::ago(cx.now(), at, cx.zone()));
        match pull.state {
            PullState::Merged => {
                let card = NowCard::new("pull-now", format!("Merged into {}", pull.base.branch));
                return card.detail(pull.closed_at.map(when).unwrap_or_default()).children(open);
            }
            PullState::Closed => {
                let card = NowCard::new("pull-now", "Closed without a merge");
                return card.detail(pull.closed_at.map(when).unwrap_or_default()).children(open);
            }
            PullState::Open => {}
        }
        let said = act::says(pull, cx);
        let card = NowCard::new("pull-now", said.text);
        if said.works {
            return card.works().detail("Nothing goes to Gitea before you accept.").children(open);
        }
        match replica.need_of(pull) {
            _ if pull.is_mergeable() => {
                let asks = pull.waits_merge();
                let send =
                    |command: Command| move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(command.clone());
                let merge = Button::new("merge", "Merge").on_click(send(Command::MergePull { pull: pull.id.clone() }));
                let later = asks.then(|| {
                    let put_off = send(Command::PutOffMerge { pull: pull.id.clone() });
                    Button::new("merge-later", "Not yet").on_click(put_off)
                });
                let merge = if asks { merge.primary() } else { merge };
                card.asks(asks).detail(why_mergeable(pull)).children(open).children(later).child(merge)
            }
            Some(PullNeed::Read) => {
                let does = if pull.conflict { "solve the conflict" } else { "correct it" };
                card.asks(true)
                    .detail(format!("Claude can answer in the code and {does}. You read the result first."))
                    .children(open)
                    .child(self.address_button(cx).primary())
            }
            _ => {
                let ask = (pull.reviewers.is_empty() && pull.teams.is_empty())
                    .then(|| self.reader_button("ask-review", "Ask a review", cx));
                card.children(open).children(ask)
            }
        }
    }

    /// Claude answers the comments in a work thread. The user reads the result there.
    fn address(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = super::workspace_of(&self.pull, cx) else { return };
        if std::mem::replace(&mut self.addressing, true) {
            return;
        }
        let turn = protocol::TurnId::new();
        let answer = cx.command_result(Command::AddressPull { pull: self.pull.clone(), workspace, turn });
        cx.spawn_in(window, async move |this, cx| {
            let started = answer.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.addressing = false;
                cx.notify();
                if started {
                    let joined = this.shown(cx).and_then(|pull| pull.review.joined.clone());
                    let open = joined.map(|thread| ("Open", Then::Go(Target::Thread(thread))));
                    go::tell("Claude answers the comments", open, window, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn facts(&self, pull: &Pull, cx: &mut Context<Self>) -> Div {
        let is_open = pull.is_open();
        let add = (pull.mine && is_open).then(|| {
            let button = Button::icon("ask-someone", Icon::Plus, "Ask someone").small().fine().quiet();
            let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::Reader, window, cx));
            with_menu(button.on_click(toggle), self.readers(&Shown::Reader, cx))
        });
        let people = pull.reviewers.iter().enumerate().map(|(at, one)| reviewer(at, one, pull, cx));
        let mut reviewers: Vec<AnyElement> = people.chain(teams(pull)).chain(dismissed(pull, cx)).collect();
        if reviewers.is_empty() {
            reviewers.push(PropRow::new("no-reviewer", "Nobody yet").soft().into_any_element());
        }
        let mut groups = vec![prop_group("Reviewers", add, reviewers, cx)];
        groups.push(prop_group("Checks", None::<Div>, checks(pull, cx), cx));
        groups.push(prop_group("Work", None::<Div>, [self.work_row(pull, cx)], cx));
        if !pull.labels.is_empty() {
            let tag = |(at, label): (usize, &String)| {
                let find = label.clone();
                let find = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    window.dispatch_action(Box::new(go::FindReviews(find.clone())), cx);
                };
                tag_button(("label", at), label.clone(), find, cx)
            };
            let tags = prop_tags(pull.labels.iter().enumerate().map(tag));
            groups.push(prop_group("Labels", None::<Div>, [tags.into_any_element()], cx));
        }
        groups.push(prop_group("Details", None::<Div>, details(pull, cx), cx));
        props(groups)
    }

    fn work_row(&self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let joined = pull.review.joined.as_ref().and_then(|thread| cx.replica().threads.get(thread));
        let Some(thread) = joined else {
            let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::Join, window, cx));
            let row = PropRow::new("join", "Add to a work").icon(Icon::Link, Tone::Text).soft().on_click(toggle);
            return with_menu(row, self.join_menu(cx)).into_any_element();
        };
        let ticket = cx.replica().work_of(&thread.id).and_then(|work| cx.replica().tickets.get(&work.ticket));
        let glyph = if ticket.is_some() { Icon::Ticket } else { Icon::Message };
        let key = ticket.map(|ticket| ticket.key.clone()).unwrap_or_default();
        PropRow::new("open-thread", thread.title.clone())
            .icon(glyph, Tone::Text)
            .side(key, Tone::Plain)
            .on_click(go::go(Target::Thread(thread.id.clone())))
            .into_any_element()
    }

    fn reader_button(&self, id: &'static str, name: &'static str, cx: &mut Context<Self>) -> Div {
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::FirstReader, window, cx));
        with_menu(Button::new(id, name).on_click(toggle), self.readers(&Shown::FirstReader, cx))
    }

    /// The people who can read the pull request of the user.
    fn readers(&self, shown: &Shown, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pull = self.shown(cx)?;
        let people = cx.replica().readers_for(pull);
        let menu = Menu::new("readers").width(220.).title("Who reads it").keyboard(self.menu.focus());
        let menu = match people.is_empty() {
            true => menu.footer(round_quiet("No colleague known on this repo yet.", cx)),
            false => people.into_iter().fold(menu, |menu, (login, asked)| {
                let name = act::name(&login);
                let ask = cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.menu.close(window, cx);
                    cx.command(Command::AskReviewer { pull: this.pull.clone(), login: login.clone() });
                    let text = format!("{} gets the request in Gitea", act::name(&login));
                    go::tell(text, None, window, cx);
                    cx.notify();
                });
                let detail = if asked { "Asked already" } else { "Gets the request in Gitea" };
                menu.item(name, ask).detail(detail).checked(asked)
            }),
        };
        self.floating(shown, Place::BelowRight, menu, cx)
    }
}

/// `Robin approved it. The checks pass.`
fn why_mergeable(pull: &Pull) -> String {
    let approved = pull.reviewers.iter().filter(|one| one.state == ReviewerState::Approved && !one.old);
    let names = words::and(approved.map(|one| act::name(&one.login)));
    let passes = pull.checks.as_ref().is_some_and(|checks| checks.state == Some(CheckState::Success));
    format!("{names} approved it.{}", if passes { " The checks pass." } else { "" })
}

/// The person, then what the person said, and if it is about an earlier commit.
fn reviewer(at: usize, reviewer: &Reviewer, pull: &Pull, cx: &App) -> AnyElement {
    let (said, tone) = match reviewer.state {
        ReviewerState::Approved => ("Approved", Tone::Good),
        ReviewerState::ChangesRequested => ("Asked for changes", Tone::Bad),
        ReviewerState::Commented => ("Commented", Tone::Plain),
        ReviewerState::Asked if reviewer.at.is_some() => ("Asked again", Tone::Plain),
        ReviewerState::Asked => ("Not yet", Tone::Plain),
    };
    let when = reviewer.at.map(|at| words::ago(cx.now(), at, cx.zone()));
    let old = if reviewer.old { "before the last push" } else { "" };
    let about = Some(old.to_string()).filter(|old| !old.is_empty());
    let tip = words::sentence(&words::join([said.to_string()].into_iter().chain(when).chain(about)));
    let url = pull.url.clone();
    let who = if cx.replica().is_user(&reviewer.login) { "You".into() } else { act::name(&reviewer.login) };
    PropRow::new(("reviewer", at), who)
        .face(reviewer.login.clone())
        .side(said, tone)
        .why(old)
        .tip(tip)
        .on_click(move |_, _, cx| cx.open_url(&url))
        .into_any_element()
}

/// The teams that the author asked. The forge does not say who of the team will answer.
fn teams(pull: &Pull) -> impl Iterator<Item = AnyElement> {
    let row = |(at, team): (usize, &String)| {
        PropRow::new(("team", at), team.clone()).icon(Icon::People, Tone::Text).side("Not yet", Tone::Plain)
    };
    pull.teams.iter().enumerate().map(row).map(IntoElement::into_any_element)
}

/// The people whose review does not count any more.
fn dismissed(pull: &Pull, cx: &App) -> impl Iterator<Item = AnyElement> {
    pull.dismissed.iter().enumerate().map(move |(at, one)| {
        let row = PropRow::new(("dismissed", at), act::name(&one.login)).face(one.login.clone());
        let row = row.side("Dismissed", Tone::Plain);
        let when = one.at.map(|at| words::sentence(&words::ago(cx.now(), at, cx.zone())));
        if let Some(when) = when { row.tip(when) } else { row }.into_any_element()
    })
}

fn checks(pull: &Pull, cx: &App) -> Vec<AnyElement> {
    let mut rows = Vec::new();
    if let Some(reason) = &pull.checks_failed {
        let when = pull.checks_at.map(|at| words::ago(cx.now(), at, cx.zone()));
        let text = when.map_or("Gitea does not give them".to_string(), |when| format!("Read {when}"));
        rows.push(
            PropRow::new("old-checks", text).icon(Icon::Alert, Tone::Plain).tip(reason.clone()).into_any_element(),
        );
    }
    match &pull.checks {
        None if pull.checks_failed.is_some() => {}
        None => rows.push(PropRow::new("no-check", "Not loaded yet").soft().into_any_element()),
        Some(checks) if checks.all.is_empty() => {
            rows.push(PropRow::new("no-check", "No checks on this commit").soft().into_any_element());
        }
        Some(checks) => {
            let mut all: Vec<_> = checks.all.iter().enumerate().collect();
            all.sort_by_key(|(_, check)| check.state);
            rows.extend(all.into_iter().map(|(at, check)| self::check(at, check)));
        }
    }
    if pull.is_open() {
        let url = pull.url.clone();
        let (text, glyph, tone) = match pull.conflict {
            true => (format!("Conflict with {}", pull.base.branch), Icon::Alert, Tone::Bad),
            false if pull.conflict_unknown => ("Conflict not known yet".to_string(), Icon::Clock, Tone::Plain),
            false => ("No conflict".to_string(), Icon::Check, Tone::Good),
        };
        let row = PropRow::new("conflict", text).icon(glyph, tone);
        let row = if pull.conflict { row.on_click(move |_, _, cx| cx.open_url(&url)) } else { row };
        rows.push(row.into_any_element());
    }
    rows
}

/// The detail of the check goes to its tooltip: the line has no room for it.
fn check(at: usize, check: &Check) -> AnyElement {
    let (glyph, tone, said) = match check.state {
        CheckState::Failure => (Icon::Halt, Tone::Bad, "Failed"),
        CheckState::Pending => (Icon::Clock, Tone::Plain, "Running"),
        CheckState::Warning => (Icon::Warning, Tone::Plain, "Warning"),
        CheckState::Success => (Icon::Check, Tone::Good, "Passed"),
        CheckState::Skipped => (Icon::StepOver, Tone::Plain, "Skipped"),
    };
    let row = PropRow::new(("check", at), check.name.clone()).icon(glyph, tone).side(said, Tone::Plain);
    let row = if check.detail.is_empty() { row } else { row.tip(check.detail.clone()) };
    let url = check.url.clone();
    if url.is_empty() { row } else { row.on_click(move |_, _, cx| cx.open_url(&url)) }.into_any_element()
}

fn details(pull: &Pull, cx: &App) -> Vec<AnyElement> {
    let still =
        |id: &'static str, name: &'static str, text: String| PropRow::new(id, name).detail(text).into_any_element();
    let mut rows = Vec::new();
    rows.extend(pull.milestone.clone().map(|milestone| still("milestone", "Milestone", milestone)));
    if !pull.assignees.is_empty() {
        let names = words::and(pull.assignees.iter().map(|login| act::name(login)));
        rows.push(still("assigned", "Assigned to", names));
    }
    rows.push(still("commits", "Commits", pull.commits.to_string()));
    rows.push(still("updated", "Updated", words::ago(cx.now(), pull.updated_at, cx.zone())));
    let url = pull.url.clone();
    let open = PropRow::new("open-forge", "Open in Gitea").icon(Icon::External, Tone::Text).soft();
    rows.push(open.on_click(move |_, _, cx| cx.open_url(&url)).into_any_element());
    rows
}
