//! What a ticket says: its facts, its questions, its text, its links and its files, then its comments and its history.

use super::{
    act,
    calls::{with_calls, without_calls},
    menus::Role,
    view::{Open, Spot, TicketView, text_of},
};
use crate::{
    client::Ask as _,
    go::{self, Target, go},
    questions::say,
    words,
};
use protocol::{
    Command, Decision, Person, Pull, PullState, SendState, Ticket, TicketComment, TicketEvent, TicketPage, TicketRef,
    TicketStage, Timestamp,
};
use std::cmp::Ordering;
use ui::prelude::*;

/// A longer comment shows its start.
const LONG: usize = 900;
/// A longer value of a field shows its start.
const VALUE: usize = 46;

/// What the end of the page tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Show {
    Comments,
    History,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    /// The page has no column for the fields.
    Fields,
    Facts,
    Questions,
    /// The questions of Claude about the ticket with the answers of the user, and how many.
    Asked(usize),
    Text,
    /// What must be true at the end, in the words of Claude.
    Criteria,
    Links,
    Files,
    Checks,
    Story,
    /// What the page does not have, and how many lines say it.
    Missing(usize),
    /// The place in the comments of the page.
    Comment(usize),
    /// The place in the history of the page.
    Event(usize),
    /// The comment that did not leave.
    Held,
    Silent,
    Write,
}

/// What is missing, then the comments and the changes that show, from the oldest.
fn story(page: &TicketPage, show: Show) -> Vec<Line> {
    let comments = page.comments.iter().enumerate().map(|(at, comment)| (comment.at, Line::Comment(at)));
    let events = page.events.iter().enumerate().map(|(at, event)| (event.at, Line::Event(at)));
    let mut told: Vec<(Timestamp, Line)> = match show {
        Show::Comments => comments.collect(),
        Show::History => events.collect(),
        Show::All => comments.chain(events).collect(),
    };
    told.sort_by(|(a, _), (b, _)| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    let missing = Some(page.missing.len()).filter(|count| *count > 0).map(Line::Missing);
    missing.into_iter().chain(told.into_iter().map(|(_, line)| line)).collect()
}

/// What the last work of the ticket proposes.
fn criteria<'a>(ticket: &Ticket, cx: &'a App) -> Option<&'a Vec<String>> {
    let works = cx.replica().works.values().filter(|work| work.ticket == ticket.id);
    let last = works.max_by_key(|work| work.started_at)?;
    last.steps.iter().filter_map(|step| step.shown()).map(|result| &result.criteria).find(|all| !all.is_empty())
}

fn cut(value: &str) -> SharedString {
    match value.trim() {
        "" => "None".into(),
        value if value.chars().count() > VALUE => {
            let start: String = value.chars().take(VALUE - 2).collect();
            format!("{}…", start.trim_end()).into()
        }
        value => value.to_string().into(),
    }
}

/// Oct 26, 10:59
fn when(at: Timestamp, cx: &App) -> String {
    format!("{}, {}", words::date(at, cx.zone()), words::time(at, cx.zone()))
}

impl TicketView {
    /// Makes the lines of the page again. The scroll stays at its place.
    pub(super) fn arrange(&mut self, cx: &mut Context<Self>) {
        let Some(ticket) = self.shown(cx) else { return };
        let asked = self.asked(cx).len();
        let mut lines = Vec::with_capacity(12);
        let shows = [
            (Line::Fields, !ticket_has_side(self.width)),
            (Line::Facts, true),
            (Line::Questions, !self.answers.is_empty() && self.work(cx).is_none() && !is_done(ticket)),
            (Line::Asked(asked), asked > 0),
            (Line::Text, true),
            (Line::Criteria, criteria(ticket, cx).is_some()),
            (
                Line::Links,
                !(self.pulls(ticket, cx).is_empty() && ticket.links.is_empty() && ticket.children.is_empty()),
            ),
            (Line::Files, !ticket.files.is_empty()),
            (Line::Checks, !self.words.checks.is_empty()),
            (Line::Story, true),
        ];
        lines.extend(shows.into_iter().filter_map(|(line, shows)| shows.then_some(line)));
        let head = lines.len();
        if let Some(page) = &self.pages.page {
            lines.extend(story(page, self.show));
        }
        if ticket.outbox.is_some() && self.show != Show::History {
            lines.push(Line::Held);
        }
        if lines.len() == head {
            lines.push(Line::Silent);
        }
        lines.push(Line::Write);
        if self.lines != lines {
            let top = self.list.logical_scroll_top();
            self.list.reset(lines.len());
            self.list.scroll_to(top);
            self.lines = lines;
            if self.starts_to_write {
                self.show_end();
            }
        }
        self.starts_to_write &= self.pages.page.is_none();
    }

    /// The pull requests of its works, and the ones that name it.
    fn pulls<'a>(&self, ticket: &Ticket, cx: &'a App) -> Vec<&'a Pull> {
        let replica = cx.replica();
        let works = replica.works.values().filter(|work| work.ticket == ticket.id);
        let made: Vec<_> = works
            .flat_map(|work| {
                let steps = work.steps.iter().filter_map(|step| step.shown()).flat_map(|result| &result.pulls);
                steps.chain(replica.threads.get(&work.thread).and_then(|thread| thread.delivered.as_ref()))
            })
            .collect();
        let is_its = |pull: &&Pull| made.contains(&&pull.id) || pull.names(&ticket.key);
        replica.pulls.values().filter(is_its).collect()
    }

    pub(super) fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.line(index, window, cx));
        let page = list(self.list.clone(), item).size_full();
        let side = ticket_has_side(self.width).then(|| ticket_side(self.fields(cx), self.width));
        let this = cx.weak_entity();
        ticket_page(page, side, self.width, move |width, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.width = width;
                this.arrange(cx);
                cx.notify();
            });
        })
        .into_any_element()
    }

    fn line(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some((line, ticket)) = self.lines.get(index).copied().zip(self.shown(cx).cloned()) else {
            return board_end().into_any_element();
        };
        let line = match line {
            Line::Fields => ticket_top(self.fields(cx)).into_any_element(),
            Line::Facts => self.facts(&ticket, cx),
            Line::Questions => self.questions(&ticket, window, cx),
            Line::Asked(_) => self.answered(cx),
            Line::Text => self.description(cx),
            Line::Criteria => Self::criteria(&ticket, cx),
            Line::Links => self.links(&ticket, cx),
            Line::Files => Self::files(&ticket, cx),
            Line::Checks => self.checks(cx),
            Line::Story => self.story_head(&ticket, cx),
            Line::Missing(_) => self.missing(&ticket, cx),
            Line::Comment(at) => self.comment(&ticket, at, cx),
            Line::Event(at) => self.event(at, cx),
            Line::Held => self.held(&ticket, cx),
            Line::Silent => self.silent(cx),
            Line::Write => self.write(window, cx),
        };
        ticket_line(line, self.width).into_any_element()
    }

    fn jump(&mut self, to: Line, cx: &mut Context<Self>) {
        if let Some(at) = self.lines.iter().position(|line| *line == to) {
            self.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.) });
        }
        cx.notify();
    }

    fn set_show(&mut self, show: Show, cx: &mut Context<Self>) {
        self.show = show;
        self.arrange(cx);
        cx.notify();
    }

    /// The comments of the page with the one that leaves.
    fn comments(&self, ticket: &Ticket) -> usize {
        let known = self.pages.page.as_ref().map_or(ticket.comments as usize, |page| page.comments.len());
        known + usize::from(ticket.outbox.is_some())
    }

    fn facts(&self, ticket: &Ticket, cx: &mut Context<Self>) -> AnyElement {
        let date = words::date(ticket.created_at, cx.zone());
        let wrote = match &ticket.reporter {
            Some(person) => format!("{} wrote it on {date}", person.name),
            None => format!("Written on {date}"),
        };
        let comments = match self.comments(ticket) {
            0 => "No comment".to_string(),
            count => words::count(count, "comment"),
        };
        let links = self.pulls(ticket, cx).len() + ticket.links.len() + ticket.children.len();
        let (done, all) = self.words.checked();
        let fact =
            |id: &'static str, icon, text: String, act: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>| {
                SubjectFact::new(id, text)
                    .icon(icon)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| act(this, cx)))
            };
        let facts = [
            Some(fact(
                "fact-author",
                Icon::Edit,
                wrote,
                |this, cx| {
                    this.set_show(Show::History, cx);
                    this.jump(Line::Story, cx);
                },
                cx,
            )),
            Some(fact(
                "fact-comments",
                Icon::Message,
                comments,
                |this, cx| {
                    this.set_show(Show::Comments, cx);
                    this.jump(Line::Story, cx);
                },
                cx,
            )),
            (links > 0).then(|| {
                fact("fact-links", Icon::Link, words::count(links, "link"), |this, cx| this.jump(Line::Links, cx), cx)
            }),
            (!ticket.files.is_empty()).then(|| {
                let count = words::count(ticket.files.len(), "file");
                fact("fact-files", Icon::Attach, count, |this, cx| this.jump(Line::Files, cx), cx)
            }),
            (all > 0).then(|| {
                fact(
                    "fact-checks",
                    Icon::Check,
                    format!("{done} of {all} checks"),
                    |this, cx| {
                        this.shows_checks = true;
                        this.jump(Line::Checks, cx);
                    },
                    cx,
                )
            }),
        ];
        let write = cx.listener(|this, _: &ClickEvent, window, cx| this.call(None, "", window, cx));
        let button = Button::new("write-comment", "Comment").before(Icon::Message).on_click(write);
        ticket_facts(facts.into_iter().flatten(), button).into_any_element()
    }

    fn questions(&self, ticket: &Ticket, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let copy = cx.listener(|this, _: &ClickEvent, window, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(this.words.questions.join("\n")));
            go::tell("Questions copied", None, window, cx);
        });
        let author = ticket.reporter.clone();
        let rows = self.answers.iter().enumerate().map(|(at, (question, field))| {
            let focused = field.focus_handle(cx).is_focused(window);
            let area = write_box(field_area(field, question.clone()), focused, None::<Div>, cx).py(px(6.));
            let ask = author.clone().map(|author| {
                let (name, question) = (author.name.clone(), question.clone());
                let ask = cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.call(Some(&author), &question, window, cx);
                });
                Button::new(("ask-author", at), format!("Ask {}", first_name(&name))).on_click(ask)
            });
            let answer = field.focus_handle(cx);
            question_line(at, question.clone(), area, ask, move |_, window, cx| answer.focus(window, cx))
        });
        let rows: Vec<_> = rows.collect();
        let title = format!("The ticket leaves {}", words::count(rows.len(), "question"));
        let copy = Button::new("copy-questions", "Copy").before(Icon::Copy).quiet().on_click(copy);
        question_card(title, copy, rows, cx).into_any_element()
    }

    /// The closed questions of the work, the last one first.
    pub(super) fn asked<'a>(&self, cx: &'a App) -> Vec<&'a Decision> {
        let Some(work) = self.work(cx) else { return Vec::new() };
        let is_its = |one: &&Decision| one.thread.as_ref() == Some(&work.thread) && one.question().is_some();
        let mut asked: Vec<_> =
            cx.replica().decisions.values().filter(is_its).filter(|one| one.answered_at.is_some()).collect();
        asked.sort_by_key(|one| std::cmp::Reverse(one.answered_at));
        asked
    }

    fn answered(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let rows = self.asked(cx).into_iter().map(|one| {
            let text = one.question().map(|(text, ..)| text.to_string()).unwrap_or_default();
            let mark = icon(Icon::Check).size(px(size::ICON)).text_color(c.text_soft);
            ResultLine::new(SharedString::from(format!("ticket-asked-{}", one.id)), mark, text)
                .end(one.answered_at.map(|at| say::moment(at, cx)).unwrap_or_default())
                .child(result_strong(say::answer_of(one).0, cx))
                .on_click(go(Target::Question(Box::new(one.clone()))))
                .into_any_element()
        });
        let rows = ticket_answers(rows.collect::<Vec<_>>(), cx);
        ticket_section("What Claude asked", cx).pt(px(8.)).child(rows).into_any_element()
    }

    fn description(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.text.is_empty() {
            return ticket_quiet("No description.", cx).into_any_element();
        }
        ticket_text(markdown("ticket-text", self.text.clone(), cx)).into_any_element()
    }

    fn criteria(ticket: &Ticket, cx: &mut Context<Self>) -> AnyElement {
        let points: Vec<_> =
            criteria(ticket, cx).into_iter().flatten().map(|point| check_line(false, point.clone(), cx)).collect();
        let why = ticket_quiet("The ticket has no criteria. Claude works with these.", cx);
        ticket_section("It is done when", cx).child(why).children(points).into_any_element()
    }

    fn links(&self, ticket: &Ticket, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let pulls = self.pulls(ticket, cx).into_iter().map(|pull| {
            let hue = match pull.state {
                PullState::Open if pull.draft => c.text_soft,
                PullState::Open => c.added,
                PullState::Merged => c.hues.violet,
                PullState::Closed => c.removed,
            };
            let id = SharedString::from(format!("pull-{}", pull.id));
            TicketLinkRow::new(id, pull.title.clone(), words::pull_life(pull))
                .lead("PR", format!("#{}", pull.number))
                .hue(hue)
                .on_click(go(Target::Review(pull.id.clone())))
        });
        let row = |how: String, other: &TicketRef| {
            let known = cx.replica().tickets.values().find(|ticket| ticket.key == other.key);
            let (known, url) = (known.map(|ticket| ticket.id.clone()), ticket.url.replace(&ticket.key, &other.key));
            let id = SharedString::from(format!("link-{how}-{}", other.key));
            TicketLinkRow::new(id, other.title.clone(), other.status.name.clone())
                .lead(how, other.key.clone())
                .hue(act::hue(other.status.stage, cx))
                .on_click(move |event, window, cx| match &known {
                    Some(ticket) => go(Target::Ticket(ticket.clone()))(event, window, cx),
                    None => cx.open_url(&url),
                })
        };
        let links = ticket.links.iter().map(|link| row(link.how.clone(), &link.ticket));
        let children = ticket.children.iter().map(|child| row("contains".into(), child));
        ticket_section("Links", cx).child(ticket_rows(pulls.chain(links).chain(children))).into_any_element()
    }

    fn files(ticket: &Ticket, cx: &mut Context<Self>) -> AnyElement {
        let rows = ticket.files.iter().enumerate().map(|(at, file)| {
            let url = file.url.clone();
            TicketLinkRow::new(("ticket-file", at), file.name.clone(), words::bytes(file.bytes))
                .icon(Icon::Attach)
                .on_click(move |_, _, cx| cx.open_url(&url))
        });
        ticket_section("Files", cx).child(ticket_rows(rows)).into_any_element()
    }

    fn checks(&self, cx: &mut Context<Self>) -> AnyElement {
        let (done, all) = self.words.checked();
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.shows_checks = !this.shows_checks;
            cx.notify();
        });
        let fold = ticket_fold("ticket-checks", "Checklist", format!("{done} of {all}"), self.shows_checks, cx);
        let groups = self.words.checks.iter().filter(|_| self.shows_checks).flat_map(|group| {
            let title = (!group.name.is_empty()).then(|| check_title(group.name.clone(), cx));
            title.into_iter().chain(group.lines.iter().map(|line| check_line(line.done, line.text.clone(), cx)))
        });
        plain_lines([fold.on_click(toggle).into_any_element()], groups).into_any_element()
    }

    fn story_head(&self, ticket: &Ticket, cx: &mut Context<Self>) -> AnyElement {
        let count = self.comments(ticket);
        let shows: &[Show] =
            if count == 0 { &[Show::Comments, Show::History] } else { &[Show::Comments, Show::History, Show::All] };
        let selected = shows.iter().position(|show| *show == self.show).unwrap_or_default();
        let shows = shows.to_vec();
        let this = cx.weak_entity();
        let bar = Segmented::new("ticket-story", selected).slim().counted("Comments", count).option("History");
        let bar = if count == 0 { bar } else { bar.option("All") };
        let bar = bar.on_pick(move |at, _, cx| {
            let Some(show) = shows.get(at).copied() else { return };
            let _ = this.update(cx, |this, cx| this.set_show(show, cx));
        });
        story_bar(bar).into_any_element()
    }

    fn missing(&self, ticket: &Ticket, cx: &mut Context<Self>) -> AnyElement {
        let texts = self.pages.page.iter().flat_map(|page| page.missing.iter().cloned());
        let url = ticket.url.clone();
        let open = text_link("open-missing", "Open in Jira", Some(Icon::External), cx)
            .on_click(move |_, _, cx| cx.open_url(&url));
        let texts = texts.map(|text| ticket_quiet(text, cx).into_any_element()).collect::<Vec<_>>();
        plain_lines(texts, [button_line([open])]).into_any_element()
    }

    fn comment(&self, ticket: &Ticket, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(page) = self.pages.page.clone() else { return ticket_quiet("", cx).into_any_element() };
        let Some(comment) = page.comments.get(at) else { return ticket_quiet("", cx).into_any_element() };
        let id = SharedString::from(format!("comment-{}", comment.id));
        let is_long = comment.body.len() > LONG;
        let is_whole = self.whole.contains(&comment.id);
        let text = markdown(SharedString::from(format!("{id}-text")), comment.body.clone(), cx);
        let name = if comment.mine { "You".to_string() } else { comment.author.name.clone() };
        let talk = TicketTalk::new(id, name, when(comment.at, cx), text).clamped(is_long && !is_whole);
        let talk = match comment.mine {
            true => talk,
            false => {
                let author = comment.author.clone();
                let reply =
                    cx.listener(move |this, _: &ClickEvent, window, cx| this.call(Some(&author), "", window, cx));
                talk.reply(Button::new(("reply", at), "Reply").small().quiet().on_click(reply))
            }
        };
        let more = is_long.then(|| {
            let id = comment.id.clone();
            let toggle = cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.whole.remove(&id) {
                    this.whole.insert(id.clone());
                }
                cx.notify();
            });
            let name = if is_whole { "Show less" } else { "Show all" };
            text_link(("comment-more", at), name, None, cx).on_click(toggle)
        });
        let waits = at + 1 == page.comments.len() && waits_for_answer(comment) && ticket.outbox.is_none();
        talk.children(more).children(waits.then(|| ticket_quiet("No answer yet", cx))).into_any_element()
    }

    fn event(&self, at: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(page) = &self.pages.page else { return ticket_quiet("", cx).into_any_element() };
        let Some(TicketEvent { author, at, field, from, to }) = page.events.get(at) else {
            return ticket_quiet("", cx).into_any_element();
        };
        // The text of these fields is too long for one line.
        let is_text = ["description", "checklist"].iter().any(|name| field.eq_ignore_ascii_case(name));
        let what = if is_text { format!("changed the {}", field.to_lowercase()) } else { field.clone() };
        let values = (!is_text).then(|| (cut(from), cut(to)));
        ticket_event(author.name.clone(), what, values, when(*at, cx), cx).into_any_element()
    }

    /// The comment that the user can still take back.
    fn held(&self, ticket: &Ticket, cx: &mut Context<Self>) -> AnyElement {
        let Some(held) = ticket.outbox.clone() else { return ticket_quiet("", cx).into_any_element() };
        let text = held.text.clone();
        let back = cx.listener(move |this, _: &ClickEvent, window, cx| this.take_back(&text, window, cx));
        let state = match held.send {
            SendState::Held { .. } => {
                let left = self.leaves.unwrap_or_default();
                let undo = Button::new("take-back", "Undo").small().on_click(back);
                talk_state(format!("Leaves for Jira in {left} s"), false, undo, cx)
            }
            SendState::Sending => talk_state("Leaves for Jira", false, Waves::new().size(14.), cx),
            SendState::Idle | SendState::Failed { .. } => {
                let why = match held.send {
                    SendState::Failed { reason } => format!("It did not leave. {reason}"),
                    _ => "It did not leave.".into(),
                };
                let (id, text) = (ticket.id.clone(), held.text.clone());
                let again = Button::new("send-again", "Send again").small().on_click(move |_, _, cx| {
                    cx.command(Command::CommentTicket { ticket: id.clone(), text: text.clone() });
                });
                let change = Button::new("take-back", "Change").small().quiet().on_click(back);
                talk_state(why, true, ends(again, change), cx)
            }
        };
        let text = markdown("held-comment-text", held.text, cx);
        TicketTalk::new("held-comment", "You", "", text).child(state).into_any_element()
    }

    fn silent(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = match (&self.pages.page, &self.pages.failed) {
            (None, Some(why)) => {
                let again = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.pages.failed = None;
                    this.read(cx);
                    cx.notify();
                });
                let again = Button::new("read-comments", "Try again").small().on_click(again);
                return talk_state(why.clone(), true, again, cx).into_any_element();
            }
            (None, None) if self.pages.is_slow => "Reading Jira…",
            (None, None) => "",
            _ if self.show == Show::Comments => "Nobody wrote a comment yet.",
            _ => "Nothing changed yet.",
        };
        ticket_quiet(text, cx).into_any_element()
    }

    fn write(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.comment.focus_handle(cx).is_focused(window);
        let who = Open::Person(Role::Called);
        let foot = (!text_of(&self.comment, cx).is_empty()).then(|| {
            let send = cx.listener(|this, _: &ClickEvent, window, cx| this.send(window, cx));
            let button = Button::new("send-comment", "Comment").key("Ctrl Enter").on_click(send);
            let call = Button::new("call-person", "@ Mention").quiet().selected(self.is_open(who));
            ends(call.on_click(Self::opens(who, cx)), button)
        });
        let field = write_box(text_area(&self.comment, "Comment in Jira"), focused, foot, cx);
        // The list opens above the whole box, so the user still reads the comment.
        write_end(with_menu(field, self.menu_of(who))).into_any_element()
    }

    /// Starts a comment, to a person or to all. The user reads it, then sends it.
    pub(super) fn call(&mut self, person: Option<&Person>, more: &str, window: &mut Window, cx: &mut Context<Self>) {
        let now = text_of(&self.comment, cx);
        let call = person.map(|person| format!("@{}", person.name)).filter(|call| !now.contains(call.as_str()));
        let parts = [now.as_str(), call.as_deref().unwrap_or_default(), more];
        let mut text = parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            text.push(' ');
        }
        write_text(&self.comment, text, window, cx);
        if self.show == Show::History {
            self.set_show(Show::Comments, cx);
        }
        self.keep(cx);
        self.comment.focus_handle(cx).focus(window, cx);
        self.starts_to_write = self.pages.page.is_none();
        self.show_end();
        cx.notify();
    }

    fn show_end(&self) {
        self.list.scroll_to(ListOffset { item_ix: self.lines.len().saturating_sub(1), offset_in_item: px(0.) });
    }

    fn people(&self, cx: &App) -> Vec<Person> {
        let ticket = self.shown(cx);
        let named = ticket.into_iter().flat_map(|ticket| [&ticket.reporter, &ticket.owner, &ticket.assignee]);
        let wrote = self.pages.page.iter().flat_map(|page| page.comments.iter().map(|comment| &comment.author));
        named.filter_map(Option::as_ref).chain(wrote).chain(&self.called).cloned().collect()
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let written = text_of(&self.comment, cx);
        if written.is_empty() {
            return;
        }
        let text = with_calls(&written, &self.people(cx));
        let sent = cx.command_result(Command::CommentTicket { ticket: self.ticket.clone(), text });
        cx.spawn_in(window, async move |this, cx| {
            if sent.await.is_err() {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // What the user typed since then stays.
                if text_of(&this.comment, cx) == written {
                    this.comment.update(cx, |comment, cx| comment.set_value("", window, cx));
                }
                if this.show == Show::History {
                    this.set_show(Show::Comments, cx);
                }
                this.keep(cx);
                this.list.scroll_to_reveal_item(this.lines.len().saturating_sub(1));
                cx.notify();
            });
        })
        .detach();
    }

    /// The comment goes back in its box, before what the user wrote there since.
    fn take_back(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        cx.command(Command::CancelComment { ticket: self.ticket.clone() });
        let parts = [without_calls(text, &self.people(cx)), text_of(&self.comment, cx)];
        let text = parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
        write_text(&self.comment, text, window, cx);
        self.comment.focus_handle(cx).focus(window, cx);
        self.keep(cx);
        cx.notify();
    }

    fn opens(menu: Open, cx: &mut Context<Self>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
        let this = cx.weak_entity();
        move |_, window, cx| {
            let _ = this.update(cx, |this, cx| this.open(menu, window, cx));
        }
    }

    fn fields(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(ticket) = self.shown(cx).cloned() else { return ticket_quiet("", cx).into_any_element() };
        let status = FieldRow::new("Status", ticket.status.name.clone())
            .dot(act::hue(ticket.status.stage, cx))
            .menu(self.menu_of(Open::Status(Spot::Field)), Self::opens(Open::Status(Spot::Field), cx));
        let person = |role: Role, mine: bool, cx: &mut Context<Self>| {
            let person = role.of(&ticket);
            FieldRow::new(role.name(), act::name_of(person, mine))
                .face(person.is_some())
                .faint(person.is_none())
                .menu(self.menu_of(Open::Person(role)), Self::opens(Open::Person(role), cx))
        };
        let me = cx.replica().tracker_account().cloned();
        let owns = ticket.owner.is_some() && ticket.owner == me;
        let has_owner = cx.replica().settings.tracker.owner_field.is_some();
        let owner = has_owner.then(|| person(Role::Owner, owns, cx));
        let own = [Some(status), owner, Some(person(Role::Assignee, ticket.mine, cx))];
        let card = field_card(own.into_iter().flatten(), cx);
        let row = |label: &'static str, value: Option<String>| {
            value.filter(|value| !value.is_empty()).map(|value| FieldRow::new(label, value))
        };
        let list = |values: &[String]| Some(values.join(", "));
        let parent = ticket.parent.as_ref().map(|parent| {
            let known = cx.replica().tickets.values().find(|ticket| ticket.key == parent.key);
            let (known, url) = (known.map(|ticket| ticket.id.clone()), ticket.url.replace(&ticket.key, &parent.key));
            FieldRow::new("Parent", parent.title.clone()).on_click(move |event, window, cx| match &known {
                Some(ticket) => go(Target::Ticket(ticket.clone()))(event, window, cx),
                None => cx.open_url(&url),
            })
        });
        let first = [
            row("Resolution", ticket.resolution.clone().filter(|_| is_done(&ticket))),
            row("Priority", ticket.priority.clone()),
            row("Type", Some(ticket.kind.clone())),
            row("Points", ticket.points.clone()),
            row("Sprint", ticket.sprint.as_ref().map(|sprint| sprint.name.clone())),
            row("Version", list(&ticket.versions)),
            row("Due date", ticket.due.clone()),
            row("Labels", list(&ticket.labels)),
            parent,
        ];
        let second = [
            row("Reporter", ticket.reporter.as_ref().map(|person| person.name.clone())),
            row("Created", Some(when(ticket.created_at, cx))),
            row("Updated", Some(when(ticket.updated_at, cx))),
        ];
        let read = self.pages.read_at.map(|at| {
            let again = cx.listener(|this, _: &ClickEvent, _, cx| this.read(cx));
            let text = format!("Read from Jira at {}", words::time(at, cx.zone()));
            text_link("read-ticket", text, None, cx).tooltip(tip("Read it again")).on_click(again)
        });
        let url = ticket.url.clone();
        let out = text_link("open-ticket", "Open in Jira", Some(Icon::External), cx)
            .on_click(move |_, _, cx| cx.open_url(&url));
        let foot = field_foot(read.into_iter().chain([out]), cx);
        let groups = [first.into_iter().flatten().collect::<Vec<_>>(), second.into_iter().flatten().collect()];
        field_column(card, groups.into_iter().map(field_group), foot).into_any_element()
    }
}

pub(super) fn is_done(ticket: &Ticket) -> bool {
    ticket.status.stage == TicketStage::Done
}

fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

fn waits_for_answer(comment: &TicketComment) -> bool {
    !comment.mine && comment.body.contains('?')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str) -> Person {
        Person { id: format!("id-{}", name.len()), name: name.into() }
    }

    #[test]
    fn what_the_page_misses_comes_before_the_comments() {
        let page = TicketPage { missing: vec!["6 older comments not shown".into()], ..Default::default() };
        assert_eq!(story(&page, Show::Comments), [Line::Missing(1)]);
        assert_eq!(story(&TicketPage::default(), Show::Comments), []);
    }

    #[test]
    fn the_history_and_the_comments_go_by_date() {
        let comment = |at: i64| TicketComment {
            id: at.to_string(),
            author: person("Wren"),
            mine: false,
            body: String::new(),
            at: Timestamp(at),
            only_for: None,
        };
        let event = |at| TicketEvent {
            author: person("Wren"),
            at: Timestamp(at),
            field: "Status".into(),
            from: String::new(),
            to: String::new(),
        };
        let page = TicketPage { comments: vec![comment(2), comment(9)], events: vec![event(5)], ..Default::default() };
        assert_eq!(story(&page, Show::All), [Line::Comment(0), Line::Event(0), Line::Comment(1)]);
        assert_eq!(story(&page, Show::History), [Line::Event(0)]);
    }

    #[test]
    fn a_value_is_short() {
        assert_eq!(cut("  "), "None");
        assert_eq!(cut("To do"), "To do");
        assert_eq!(cut(&"word ".repeat(20)).chars().count(), 45);
    }
}
