//! The commits of the pull request. When it merges on the page, they go down their branch and join the base.

use crate::{
    client::{Ask as _, News},
    words,
};
use protocol::{Pull, PullCommits, PullId, PullState, Query, Reply, Timestamp, replica::Touch};
use std::time::Duration;
use ui::{
    pixel::{JOINS, ring, spot_of},
    prelude::*,
};

const RING: f32 = 30.;

enum Load {
    Started,
    Ready(PullCommits),
    Failed(String),
}

pub struct Commits {
    pull: PullId,
    load: Load,
    /// The last commit and the date of the pull request at the last reading.
    seen: Option<(String, Timestamp)>,
    /// The pull request was open at the last look.
    is_open: bool,
    /// The user has the commits on the screen.
    is_shown: bool,
    /// The commits are on their way to the base.
    is_merging: bool,
    _news: Subscription,
}

impl Commits {
    pub fn new(pull: PullId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut this = Self {
                pull,
                load: Load::Started,
                seen: None,
                is_open: false,
                is_shown: false,
                is_merging: false,
                _news: cx.subscribe_in(&cx.client(), window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => {
                        this.seen = None;
                        this.look(None, cx);
                    }
                    News::Touch(Touch::Pull(pull)) if *pull == this.pull => this.look(Some(window), cx),
                    _ => {}
                }),
            };
            this.look(None, cx);
            this
        })
    }

    /// The tab of the commits comes on the screen or leaves it.
    pub fn show(&mut self, is_shown: bool) {
        self.is_shown = is_shown;
    }

    /// The page still says that the pull request is open.
    pub fn is_merging(&self) -> bool {
        self.is_merging
    }

    /// Follows the pull request. The first state has no window, because it moves nothing.
    fn look(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let Some(pull) = cx.replica().pulls.get(&self.pull) else { return };
        let (is_open, is_merged) = (pull.is_open(), pull.state == PullState::Merged);
        let seen = Some((pull.head.sha.clone(), pull.updated_at));
        let was_open = std::mem::replace(&mut self.is_open, is_open);
        let has_commits = matches!(&self.load, Load::Ready(commits) if !commits.list.is_empty());
        let moves = was_open && is_merged && has_commits && self.is_shown && !motion::is_still(cx);
        if let Some(window) = window.filter(|_| moves) {
            self.merge(window, cx);
        }
        // The forge answers again, so a reading that failed can pass. A merge keeps the commits on the screen.
        if (seen != self.seen && !moves) || matches!(self.load, Load::Failed(_)) {
            self.seen = seen;
            self.read(cx);
        }
        cx.notify();
    }

    fn merge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.is_merging = true;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs_f32(JOINS)).await;
            this.update_in(cx, |this, window, cx| {
                this.is_merging = false;
                cx.notify();
                if let Some(place) = spot_of(JOINED, window, cx).filter(|_| this.is_shown) {
                    let at = place.center();
                    ring((at.x.into(), at.y.into()), RING, cx.colors().hues.violet, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The list on the screen stays while the new one comes.
    fn read(&mut self, cx: &mut Context<Self>) {
        if matches!(self.load, Load::Failed(_)) {
            self.load = Load::Started;
        }
        let commits = cx.ask(Query::Commits { pull: self.pull.clone() });
        cx.spawn(async move |this, cx| {
            let answer = commits.await;
            this.update(cx, |this, cx| {
                match answer {
                    Ok(Reply::Commits(commits)) => this.load = Load::Ready(commits),
                    Ok(_) => {}
                    Err(_) if matches!(this.load, Load::Ready(_)) => {}
                    Err(refusal) => this.load = Load::Failed(words::refusal_line(&refusal)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn list(&self, commits: &PullCommits, pull: &Pull, cx: &App) -> Div {
        let row = |(at, commit): (usize, &protocol::PullCommit)| {
            let when = words::ago(cx.now(), commit.at, cx.zone());
            commit_row(at, commit.title.clone(), words::sentence(&commit.author), when, cx).into_any_element()
        };
        let mut rows: Vec<_> = commits.list.iter().enumerate().map(row).collect();
        let is_merged = pull.state == PullState::Merged;
        if is_merged {
            let text = (!self.is_merging).then(|| format!("Merged into {}", pull.base.branch));
            rows.push(commit_base(text, cx).into_any_element());
        }
        commit_list(commits.list.len(), is_merged, rows)
    }
}

impl Render for Commits {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.commits").entered();
        let page = commit_part();
        let Some(pull) = cx.replica().pulls.get(&self.pull) else { return page };
        match &self.load {
            // The list takes its place when it is here. A wait of a second needs no word at this place.
            Load::Started => page,
            Load::Ready(commits) if commits.list.is_empty() => page,
            Load::Ready(commits) => {
                let hidden = (commits.count as usize).saturating_sub(commits.list.len());
                let hidden = (hidden > 0).then(|| faint_line(format!("{} before", words::count(hidden, "commit")), cx));
                page.child(subject_section("Commits", hidden, cx)).child(self.list(commits, pull, cx))
            }
            Load::Failed(reason) => {
                let again = Button::new("commits-retry", "Retry")
                    .before(Icon::Refresh)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.read(cx)));
                let card = NowCard::new("commits-failed", "The commits did not load").detail(reason.clone());
                page.child(subject_section("Commits", None::<Div>, cx))
                    .child(round_space())
                    .child(card.small().child(again))
            }
        }
    }
}
