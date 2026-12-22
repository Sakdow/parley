//! The posts in the card of the swarm: the questions to the user first, then the newest posts. The answers come under
//! their question.

use super::TeamPanel;
use crate::{
    client::Ask as _,
    team::{self, Agent},
    words,
};
use protocol::{Member, Post, PostKind, replica::OpenThread};
use std::cmp::Reverse;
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
    /// Progress shows on the row of its agent, so the list keeps only what the team says to each other.
    fn keeps(self, post: &Post) -> bool {
        match self {
            Self::All => post.kind != PostKind::Report,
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

/// Each kind has its hue, so the eye finds the questions and the tasks. Progress stays plain.
fn kind_hue(kind: PostKind, cx: &App) -> Option<Hsla> {
    let hues = cx.colors().hues;
    match kind {
        PostKind::Report => None,
        PostKind::Fact => Some(hues.blue),
        PostKind::Question => Some(hues.amber),
        PostKind::Answer | PostKind::Done => Some(hues.sage),
        PostKind::Task => Some(hues.violet),
    }
}

impl TeamPanel {
    pub(super) fn posts(&self, card: SwarmCard, open: &OpenThread, team: &[Agent], cx: &Context<Self>) -> SwarmCard {
        let all = team::posts(open);
        if !all.iter().any(|post| Filter::All.keeps(post)) {
            let empty = Empty::new(Icon::Team, "No posts yet", "Facts, questions and tasks of the agents show here.");
            return card.item(empty);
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
        let mut tops: Vec<&Post> = shown.iter().copied().filter(|post| !under(post)).collect();
        tops.sort_by_key(|post| (!team::waits(post, &all, team), Reverse(post.at)));
        let card = card.item(filters.on_pick(pick));
        tops.into_iter().take(LAST_POSTS).fold(card, |card, post| {
            let answers = shown.iter().filter(|answer| answer.answers.as_ref() == Some(&post.id));
            let answers = answers.map(|answer| self.post_row(answer, team, &all, cx)).collect();
            card.item(self.post_row(post, team, &all, cx).answers(answers))
        })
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
        .hue(kind_hue(post.kind, cx))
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
}
