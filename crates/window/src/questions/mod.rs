//! The questions of Claude, with their answers: all of them on a page, or the ones of one conversation beside it. The
//! ones that wait come first, and the user answers them here.

mod draw;
pub mod say;

pub use say::asked;

use crate::{
    client::{Ask as _, News},
    go, words,
};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use protocol::{
    Answer, Command, Decision, DecisionId, Query, QuestionPage, Reply, ThreadId, Timestamp, WorkspaceId,
    replica::Touch, search_words,
};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};
use ui::prelude::*;

/// The questions of one request to the engine.
const PAGE: u32 = 60;
const DAY: Duration = Duration::from_hours(24);
/// The lines of the box where the user writes an answer.
const ROWS: (usize, usize) = (1, 8);

#[derive(Debug, Clone, PartialEq)]
enum Line {
    Head,
    Group { name: SharedString, count: Option<usize> },
    Question { decision: Box<Decision>, parted: bool },
    More,
    End,
}

/// The answers that the user wrote and did not send. They come back when the page opens again.
#[derive(Default)]
struct Unsent(HashMap<DecisionId, SharedString>);

impl Global for Unsent {}

/// The answer in the words of the user, before it goes.
struct Own {
    input: Entity<TextareaState>,
    _sent: Subscription,
}

pub struct QuestionsPage {
    workspace: Option<WorkspaceId>,
    /// Only the questions of this conversation. The list then has no title and no search.
    thread: Option<ThreadId>,
    search: Entity<InputState>,
    /// The answered questions that the engine gave for this search.
    past: Vec<Decision>,
    more: bool,
    asked: Task<()>,
    lines: Vec<Line>,
    /// The questions that the user opened, and the ones that wait and that the user closed.
    turned: HashSet<DecisionId>,
    /// The choices that the user ticked and did not send, when a question takes many.
    ticked: HashMap<DecisionId, Vec<u32>>,
    own: HashMap<DecisionId, Own>,
    /// The questions whose answer is on its way. What the user wrote stays until the engine takes it.
    sending: HashSet<DecisionId>,
    picked: Option<DecisionId>,
    list: ListState,
    focus: FocusHandle,
    _news: Subscription,
    _search: Subscription,
}

impl QuestionsPage {
    pub fn new(workspace: Option<WorkspaceId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        Self::make(workspace, None, window, cx)
    }

    /// The questions of one conversation.
    pub fn of_thread(thread: ThreadId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let workspace = cx.replica().threads.get(&thread).map(|thread| thread.workspace.clone());
        Self::make(workspace, Some(thread), window, cx)
    }

    fn make(
        workspace: Option<WorkspaceId>,
        thread: Option<ThreadId>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search a question or an answer"));
            let mut this =
                Self {
                    workspace,
                    thread,
                    past: Vec::new(),
                    more: false,
                    asked: Task::ready(()),
                    lines: Vec::new(),
                    turned: HashSet::new(),
                    ticked: HashMap::new(),
                    own: HashMap::new(),
                    sending: HashSet::new(),
                    picked: None,
                    list: ListState::new(0, ListAlignment::Top, px(200.)),
                    focus: cx.focus_handle(),
                    _news: cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news: &News, window, cx| {
                        match news {
                            News::Loaded => this.read(false, window, cx),
                            News::Touch(Touch::Shell | Touch::Pull(_) | Touch::Ticket(_) | Touch::Work(_)) => {
                                this.lay(window, cx);
                            }
                            _ => {}
                        }
                    }),
                    _search: cx.subscribe_in(&search, window, |this: &mut Self, _, event: &InputEvent, window, cx| {
                        if matches!(event, InputEvent::Change) {
                            this.read(false, window, cx);
                        }
                    }),
                    search,
                };
            this.read(false, window, cx);
            this
        })
    }

    /// Asks the engine for the answered questions of the search. With `older`, for the ones after those of the page.
    fn read(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.clone() else { return };
        let before = self.past.last().and_then(|decision| decision.answered_at).filter(|_| older);
        let text = self.search.read(cx).value().to_string();
        let page = cx.ask(Query::Questions { workspace, thread: self.thread.clone(), text, before, limit: PAGE });
        self.asked = cx.spawn_in(window, async move |this, cx| {
            let Ok(Reply::Questions(QuestionPage { questions, more })) = page.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                if !older {
                    this.past.clear();
                }
                this.past.extend(questions);
                this.more = more;
                this.lay(window, cx);
            });
        });
        self.lay(window, cx);
    }

    fn is_searching(&self, cx: &App) -> bool {
        !self.search.read(cx).value().trim().is_empty()
    }

    /// The questions that wait, then the answered ones. The replica has the last state of the ones of today.
    fn questions(&self, cx: &App) -> (Vec<Decision>, Vec<Decision>) {
        let replica = cx.replica();
        let words = search_words(&self.search.read(cx).value());
        let wanted = |decision: &&Decision| {
            self.workspace.as_ref() == Some(&decision.workspace)
                && (self.thread.is_none() || decision.thread == self.thread)
                && decision.question().is_some()
                && decision.holds(&words, &say::title_of(decision, cx))
        };
        let known = replica.decisions.values().filter(wanted);
        let (mut waits, mut past): (Vec<_>, Vec<_>) = known.cloned().partition(Decision::is_open);
        waits.extend(replica.agent_questions().filter(|question| wanted(&question)));
        past.retain(|decision| decision.shown_answer().is_some());
        let here = self.past.iter().filter(|decision| !replica.decisions.contains_key(&decision.id));
        past.extend(here.filter(wanted).cloned());
        waits.sort_by_key(|decision| std::cmp::Reverse(decision.created_at));
        past.sort_by_key(|decision| std::cmp::Reverse(decision.answered_at));
        (waits, past)
    }

    fn lay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _span = tracing::debug_span!("questions.rows").entered();
        let (waits, past) = self.questions(cx);
        if self.thread.is_some() {
            let mut lines = Vec::new();
            push(&mut lines, waits.into_iter().chain(past).collect());
            return self.set_lines(lines, window, cx);
        }
        let mut lines = vec![Line::Head];
        if !waits.is_empty() {
            lines.push(Line::Group { name: "Waiting for you".into(), count: Some(waits.len()) });
            push(&mut lines, waits);
        }
        let mut group: Option<usize> = None;
        for decision in past {
            let day = day_of(decision.answered_at.unwrap_or(decision.created_at), cx);
            let same = group.and_then(|at| match lines.get_mut(at) {
                Some(Line::Group { name, count: Some(count) }) if *name == day => Some(count),
                _ => None,
            });
            let parted = same.is_some();
            match same {
                Some(count) => *count += 1,
                None => {
                    group = Some(lines.len());
                    lines.push(Line::Group { name: day, count: Some(1) });
                }
            }
            lines.push(Line::Question { decision: Box::new(decision), parted });
        }
        // The list can stop in the middle of its last day.
        if self.more
            && let Some(Line::Group { count, .. }) = group.and_then(|at| lines.get_mut(at))
        {
            *count = None;
        }
        self.set_lines(lines, window, cx);
    }

    fn set_lines(&mut self, mut lines: Vec<Line>, window: &mut Window, cx: &mut Context<Self>) {
        if self.more {
            lines.push(Line::More);
        }
        lines.push(Line::End);
        if self.lines != lines {
            let top = self.list.logical_scroll_top();
            self.list.reset(lines.len());
            self.list.scroll_to(top);
            self.lines = lines;
        }
        let shown: HashSet<DecisionId> = self.decisions().map(|decision| decision.id.clone()).collect();
        self.ticked.retain(|id, _| shown.contains(id));
        if self.picked.as_ref().is_some_and(|picked| !shown.contains(picked)) {
            self.picked = None;
        }
        let open: Vec<DecisionId> =
            self.decisions().filter(|decision| self.is_open(decision)).map(|decision| decision.id.clone()).collect();
        open.into_iter().for_each(|id| self.make_own(id, window, cx));
        cx.notify();
    }

    fn decisions(&self) -> impl Iterator<Item = &Decision> {
        self.lines.iter().filter_map(|line| match line {
            Line::Question { decision, .. } => Some(&**decision),
            _ => None,
        })
    }

    fn decision(&self, id: &DecisionId) -> Option<&Decision> {
        self.decisions().find(|decision| &decision.id == id)
    }

    /// A question that waits is open until the user closes it. An answered one is closed until the user opens it.
    fn is_open(&self, decision: &Decision) -> bool {
        decision.is_open() != self.turned.contains(&decision.id)
    }

    /// Opens one question. The search finds one that is older than the list.
    pub fn open(&mut self, decision: &Decision, window: &mut Window, cx: &mut Context<Self>) {
        if self.decision(&decision.id).is_none() {
            let text = crate::words::question_of(decision);
            self.search.update(cx, |search, cx| search.set_value(text, window, cx));
            self.read(false, window, cx);
        }
        if !self.is_open(decision) {
            self.toggle(&decision.id, window, cx);
        }
        self.picked = Some(decision.id.clone());
        let is_it = |line: &Line| matches!(line, Line::Question { decision: one, .. } if one.id == decision.id);
        if let Some(line) = self.lines.iter().position(is_it) {
            self.list.scroll_to_reveal_item(line);
        }
        cx.notify();
    }

    fn toggle(&mut self, id: &DecisionId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.turned.remove(id) {
            self.turned.insert(id.clone());
        }
        self.picked = Some(id.clone());
        self.lay(window, cx);
    }

    fn make_own(&mut self, id: DecisionId, window: &mut Window, cx: &mut Context<Self>) {
        if self.own.contains_key(&id) {
            return;
        }
        let waits = self.decision(&id).is_some_and(Decision::is_open);
        let has_choices =
            self.decision(&id).and_then(Decision::question).is_some_and(|(_, choices, _)| !choices.is_empty());
        let hint = match (waits, has_choices) {
            (true, true) => "Or write your answer",
            (true, false) => "Write your answer",
            (false, _) => "Or write another answer",
        };
        let input = cx
            .new(|cx| TextareaState::new(window, cx).auto_grow(ROWS.0, ROWS.1).submit_on_enter(true).placeholder(hint));
        let sent = cx.subscribe_in(&input, window, {
            let id = id.clone();
            move |this: &mut Self, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { shift: false, .. } => this.send(&id, window, cx),
                InputEvent::Change => this.keep(&id, cx),
                _ => {}
            }
        });
        if let Some(text) = cx.try_global::<Unsent>().and_then(|unsent| unsent.0.get(&id)).cloned() {
            write_text(&input, text, window, cx);
        }
        self.own.insert(id, Own { input, _sent: sent });
    }

    fn keep(&mut self, id: &DecisionId, cx: &mut Context<Self>) {
        let Some(text) = self.own.get(id).map(|own| own.input.read(cx).value()) else { return };
        let unsent = &mut cx.default_global::<Unsent>().0;
        if text.trim().is_empty() {
            unsent.remove(id);
        } else {
            unsent.insert(id.clone(), text);
        }
        cx.notify();
    }

    /// A choice goes at once, except when the question takes many.
    fn choose(&mut self, id: &DecisionId, index: u32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(decision) = self.decision(id) else { return };
        let Some((_, choices, many)) = decision.question() else { return };
        if index as usize >= choices.len() {
            return;
        }
        if !many {
            let answer = Answer::Choose { picked: vec![index], text: None };
            return self.answer(id, answer, window, cx);
        }
        let mut ticked = self.ticks(decision);
        match ticked.iter().position(|ticked| *ticked == index) {
            Some(at) => drop(ticked.remove(at)),
            None => ticked.push(index),
        }
        ticked.sort_unstable();
        self.ticked.insert(id.clone(), ticked);
        cx.notify();
    }

    /// The choices that show a mark: the ones of the user on this page, or else the ones of the answer.
    fn ticks(&self, decision: &Decision) -> Vec<u32> {
        let given = || match decision.shown_answer() {
            Some(Answer::Choose { picked, .. }) => picked.clone(),
            _ => Vec::new(),
        };
        self.ticked.get(&decision.id).cloned().unwrap_or_else(given)
    }

    /// Sends the ticked choices and the words of the user.
    fn send(&mut self, id: &DecisionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(decision) = self.decision(id) else { return };
        let many = decision.question().is_some_and(|(_, _, many)| many);
        let picked = if many { self.ticks(decision) } else { Vec::new() };
        let written = self.own.get(id).map(|own| own.input.read(cx).value().trim().to_string());
        let text = written.filter(|text| !text.is_empty());
        if text.is_none() && picked.is_empty() {
            return;
        }
        self.answer(id, Answer::Choose { picked, text }, window, cx);
    }

    fn answer(&mut self, id: &DecisionId, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(decision) = self.decision(id).cloned() else { return };
        if decision.shown_answer() == Some(&answer) || !self.sending.insert(id.clone()) {
            return;
        }
        let words = match &answer {
            Answer::Choose { text, .. } => text.clone(),
            _ => None,
        };
        let told = (!decision.is_open()).then(|| say::changed(&decision, &answer, cx));
        let command = match (cx.replica().asked_by_agent(&decision), answer) {
            (_, answer) if told.is_some() => Command::ChangeAnswer { decision: Box::new(decision), answer },
            (Some(post), Answer::Choose { text: Some(text), .. }) => {
                let to = Some(post.from.clone());
                Command::Post { thread: post.thread.clone(), to, text, answers: Some(post.id.clone()) }
            }
            (_, answer) => Command::Decide { decision: decision.id, answer },
        };
        let (done, id) = (cx.command_result(command), id.clone());
        cx.spawn_in(window, async move |this, cx| {
            let is_done = done.await.is_ok();
            let _ = this.update_in(cx, |this, window, cx| {
                this.sending.remove(&id);
                if is_done {
                    this.answered(&id, words, window, cx);
                    told.into_iter().for_each(|told| go::tell(told, None, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The engine has the answer. Words that did not go with it stay in the box of the question.
    fn answered(&mut self, id: &DecisionId, sent: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.ticked.remove(id);
        let written = self.own.get(id).map(|own| own.input.read(cx).value().trim().to_string());
        if written.is_some_and(|written| written.is_empty() || Some(written) == sent) {
            self.own.remove(id);
            cx.default_global::<Unsent>().0.remove(id);
        }
        self.lay(window, cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_value("", window, cx));
        self.read(false, window, cx);
    }

    /// The arrows move in the list, Enter opens a question, and a digit takes a choice of an open one.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() {
            return;
        }
        if key == "escape" && self.is_searching(cx) && self.search.focus_handle(cx).is_focused(window) {
            self.clear(window, cx);
            return cx.stop_propagation();
        }
        if !self.focus.is_focused(window) {
            return;
        }
        match (key, self.picked.clone()) {
            ("down", _) => self.step(1, cx),
            ("up", _) => self.step(-1, cx),
            ("/", _) if self.thread.is_none() => self.search.focus_handle(cx).focus(window, cx),
            ("enter", Some(id)) => self.toggle(&id, window, cx),
            (digit, Some(id)) if self.decision(&id).is_some_and(|one| self.is_open(one)) => {
                match digit.parse::<u32>() {
                    Ok(digit @ 1..=9) => self.choose(&id, digit - 1, window, cx),
                    _ => return,
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let ids: Vec<DecisionId> = self.decisions().map(|decision| decision.id.clone()).collect();
        let here = self.picked.as_ref().and_then(|picked| ids.iter().position(|id| id == picked));
        let next = here.map_or(0, |here| here.saturating_add_signed(by).min(ids.len().saturating_sub(1)));
        self.picked = ids.get(next).cloned();
        let is_picked =
            |line: &Line| matches!(line, Line::Question { decision, .. } if Some(&decision.id) == self.picked.as_ref());
        if let Some(line) = self.lines.iter().position(is_picked) {
            // The head of the page comes back with its first question.
            self.list.scroll_to_reveal_item(if line <= 2 { 0 } else { line });
        }
        cx.notify();
    }
}

fn push(lines: &mut Vec<Line>, decisions: Vec<Decision>) {
    let rows = decisions.into_iter().enumerate();
    lines.extend(rows.map(|(at, decision)| Line::Question { decision: Box::new(decision), parted: at > 0 }));
}

fn day_of(at: Timestamp, cx: &App) -> SharedString {
    let (now, zone) = (cx.now(), cx.zone());
    if words::same_day(now, at, zone) {
        "Today".into()
    } else if words::same_day(at + DAY, now, zone) {
        "Yesterday".into()
    } else {
        words::date(at, zone).into()
    }
}

impl Focusable for QuestionsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for QuestionsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.questions").entered();
        if self.thread.is_some() && self.decisions().next().is_none() {
            let nothing =
                Empty::new(Icon::Ask, "No questions yet", "A question of Claude shows here, and its answer stays.");
            return side_list("questions", "Questions", &self.focus, nothing).into_any_element();
        }
        let item = cx.processor(|this: &mut Self, index: usize, window, cx| this.line(index, window, cx));
        let questions = list(self.list.clone(), item).size_full();
        let page = match self.thread {
            Some(_) => side_list("questions", "Questions", &self.focus, questions),
            None => board_page("questions", "Questions", &self.focus, questions),
        };
        page.capture_key_down(cx.listener(Self::key_down)).into_any_element()
    }
}
