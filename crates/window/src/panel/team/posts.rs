//! The posts of the team, and the box where the user writes to it.

use super::TeamPanel;
use crate::{
    client::Ask as _,
    team::{self, Agent},
    words,
};
use gpui_kit::component::input::{InputEvent, InputState};
use protocol::{Command, Member, Post, PostId, PostKind, replica::OpenThread};
use ui::prelude::*;

/// The newest posts say the most.
const LAST_POSTS: usize = 60;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Filter {
    #[default]
    All,
    Questions,
    Facts,
    Tasks,
}

const FILTERS: [(Filter, &str); 4] =
    [(Filter::All, "All"), (Filter::Questions, "Questions"), (Filter::Facts, "Facts"), (Filter::Tasks, "Tasks")];

impl Filter {
    fn keeps(self, post: &Post) -> bool {
        match self {
            Self::All => true,
            Self::Questions => matches!(post.kind, PostKind::Question | PostKind::Answer),
            Self::Facts => post.kind == PostKind::Fact,
            Self::Tasks => matches!(post.kind, PostKind::Task | PostKind::Done),
        }
    }
}

fn kind_word(kind: PostKind) -> &'static str {
    match kind {
        PostKind::Report => "Progress",
        PostKind::Fact => "Fact",
        PostKind::Question => "Question",
        PostKind::Answer => "Answer",
        PostKind::Task => "Task",
        PostKind::Done => "Done",
    }
}

impl TeamPanel {
    /// The posts of the team. The answers come under their question.
    pub(super) fn posts(&self, open: &OpenThread, team: &[Agent], cx: &Context<Self>) -> Option<Div> {
        let all = team::posts(open);
        if all.is_empty() {
            return None;
        }
        let count = |filter: Filter| all.iter().filter(|post| filter.keeps(post)).count();
        let picked = FILTERS.iter().position(|(filter, _)| *filter == self.filter).unwrap_or_default();
        let filters = FILTERS
            .iter()
            .fold(Segmented::new("post-filter", picked), |all, (filter, label)| all.counted(*label, count(*filter)));
        let this = cx.entity().downgrade();
        let pick = move |index: usize, _: &mut Window, cx: &mut App| {
            let filter = FILTERS.get(index).map(|(filter, _)| *filter).unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.filter = filter;
                cx.notify();
            });
        };
        let shown: Vec<&Post> = all.iter().copied().filter(|post| self.filter.keeps(post)).collect();
        let under = |post: &Post| post.answers.as_ref().is_some_and(|question| shown.iter().any(|p| p.id == *question));
        let tops: Vec<&Post> = shown.iter().copied().filter(|post| !under(post)).collect();
        let rows = tops.iter().skip(tops.len().saturating_sub(LAST_POSTS)).map(|post| {
            let answers = shown.iter().filter(|answer| answer.answers.as_ref() == Some(&post.id));
            let answers = answers.map(|answer| self.post_row(answer, team, &all, cx)).collect();
            self.post_row(post, team, &all, cx).answers(answers)
        });
        Some(lens_section_with("Posts", filters.on_pick(pick), cx).child(post_feed(rows)))
    }

    /// The posts of one agent.
    pub(super) fn posts_of(&self, agent: &Agent, open: &OpenThread, team: &[Agent], cx: &Context<Self>) -> Option<Div> {
        let all = team::posts(open);
        let rows = agent.posts.iter().map(|post| self.post_row(post, team, &all, cx));
        (!agent.posts.is_empty()).then(|| lens_section("Its posts", cx).child(post_feed(rows)))
    }

    fn post_row(&self, post: &Post, team: &[Agent], all: &[&Post], cx: &Context<Self>) -> PostRow {
        let asks = team::waits(post, all, team);
        let text = markdown(SharedString::from(format!("post-text-{}", post.id)), post.text.clone(), cx);
        let row = PostRow::new(
            SharedString::from(format!("post-{}", post.id)),
            team::name_of(&post.from, team),
            kind_word(post.kind),
            text,
        )
        .claude(post.from == Member::Claude)
        .to(post.to.as_ref().map(|to| team::name_of(to, team)))
        .at(words::time(post.at, cx.zone()))
        .asks(asks);
        if !asks {
            return row;
        }
        let question = post.id.clone();
        let reply = cx.listener(move |this, _: &ClickEvent, window, cx| this.answer(question.clone(), window, cx));
        row.child(Button::new(SharedString::from(format!("answer-{}", post.id)), "Reply").small().on_click(reply))
    }

    /// The box at the bottom of the team.
    pub(super) fn post_box(
        &self,
        field: &Entity<InputState>,
        open: &OpenThread,
        team: &[Agent],
        cx: &Context<Self>,
    ) -> PostBox {
        let post_box = PostBox::new(field);
        let Some(question) = self.answering.as_ref().and_then(|id| open.posts.get(id)) else { return post_box };
        let name = team::name_of(&question.from, team);
        let text = question.text.lines().next().unwrap_or_default();
        let cancel = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.answering = None;
            cx.notify();
        });
        post_box.answering(format!("Answer to {name}: {text}"), cancel)
    }

    /// Answers a question of an agent in the box of the team.
    pub fn answer(&mut self, question: PostId, window: &mut Window, cx: &mut Context<Self>) {
        self.show(None, cx);
        self.answering = Some(question);
        let field = self.field(window, cx);
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub(super) fn field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(field) = &self.field {
            return field.clone();
        }
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Post to the team, or @ one agent"));
        let events = cx.subscribe_in(&field, window, |this, _, event, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.send_post(window, cx);
            }
        });
        self.field = Some(field.clone());
        self.field_events = Some(events);
        field
    }

    fn send_post(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.field.clone() else { return };
        let text = field.read(cx).value().trim().to_string();
        let post = {
            let replica = cx.replica();
            let Some(open) = replica.open.get(&self.thread) else { return };
            match &self.answering {
                Some(question) => (None, text, Some(question.clone()), open.posts.len()),
                None => {
                    let (to, text) = team::addressee(&text, &team::of(open));
                    (to, text, None, open.posts.len())
                }
            }
        };
        let (to, text, answers, count) = post;
        if text.is_empty() {
            return;
        }
        if answers.is_none() {
            self.follow = Some(count);
        }
        cx.command(Command::Post { thread: self.thread.clone(), to, text, answers });
        field.update(cx, |field, cx| field.set_value("", window, cx));
        self.answering = None;
        cx.notify();
    }
}
