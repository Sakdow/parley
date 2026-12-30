//! What the page of the reviews draws: its head, the cards of a link and of the forge, the groups and the rows.

use super::{Line, Pasted, ReviewsPage, Step, act, say};
use crate::{
    client::Ask as _,
    go::{Section, Target, go},
    words,
};
use protocol::{Command, PullId, RefusalCode};
use ui::prelude::*;

impl ReviewsPage {
    pub(super) fn page(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let notices = self.notices(cx);
        let body = self.body(cx);
        let head = board_head("Reviews", [] as [Div; 0]).child(board_tools([
            self.repo_filter(cx),
            board_search(Field::new(&self.search, "Search, or paste a Gitea link").icon(Icon::Search))
                .into_any_element(),
        ]));
        let head = board_heads(head, notices);
        board_page("reviews", "Reviews", &self.focus, board_under(head, body))
            .capture_key_down(cx.listener(Self::key_down))
    }

    /// What the forge or a pasted link says, over the rows.
    fn notices(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut notices = Vec::new();
        let read = &cx.replica().forge;
        let is_away = read.refusal.as_ref().is_some_and(|refusal| refusal.code == RefusalCode::Offline);
        if is_away {
            let at = read.at.map(|at| format!(" The list is from {}.", words::time(at, cx.zone()))).unwrap_or_default();
            let retry = |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.command(Command::CheckPulls);
            let card = NowCard::new("offline", format!("Gitea does not answer.{at}")).quiet();
            notices.push(card.child(Button::new("retry-forge", "Retry").on_click(retry)).into_any_element());
        }
        let forge = &cx.replica().settings.forge;
        if !self.lines.is_empty() && !(forge.has_token && forge.url.is_some()) {
            let open = Button::new("no-forge", "Open Settings").on_click(go(Target::Settings(Section::Reviews)));
            let card = NowCard::new("forge-off", "Gitea is not connected. This list is old.").quiet();
            notices.push(card.child(open).into_any_element());
        }
        if let Some(pasted) = &self.pasted {
            notices.push(Self::pasted_card(pasted, cx));
        }
        if say::is_foreign(&self.search.read(cx).value()) {
            let card = NowCard::new("foreign", "This link is not on the Gitea of your settings.").small().fails();
            notices.push(card.into_any_element());
        }
        notices
    }

    fn body(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let has_token = cx.replica().settings.forge.has_token;
        if !self.lines.is_empty() {
            let item = cx.processor(|this: &mut Self, index: usize, _, cx| this.line(index, cx));
            return div()
                .id("pulls")
                .test_support()
                .role(gpui_kit::accesskit::Role::List)
                .aria_label("PRs")
                .size_full()
                .child(list(self.list.clone(), item).size_full())
                .into_any_element();
        }
        let text = self.search.read(cx).value();
        let text = text.trim();
        if !self.settled || self.pasted.is_some() || say::is_foreign(text) {
            return board_end().into_any_element();
        }
        if !has_token {
            let open = go(Target::Settings(Section::Reviews));
            let open = Button::new("no-token", "Open Settings").primary().on_click(open);
            return board_nothing("Gitea token missing", "No PR arrives without it.", Some(open), cx)
                .into_any_element();
        }
        if text.is_empty() && self.repo.is_none() {
            let detail = "A PR shows up here when someone asks for your review, or when you open one.";
            return board_nothing("No PR yet", detail, None::<Button>, cx).into_any_element();
        }
        let clear = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.search.update(cx, |search, cx| search.set_value("", window, cx));
            this.filter(None, cx);
            this.search.focus_handle(cx).focus(window, cx);
        });
        let detail = match &self.repo {
            _ if text.is_empty() => "No PR in this repo.".to_string(),
            Some(repo) => format!("Nothing matches “{text}” in {}.", say::repo_name(repo)),
            None => format!("Nothing matches “{text}”."),
        };
        board_nothing("", detail, Some(Button::new("show-all", "Show all").on_click(clear)), cx).into_any_element()
    }

    fn repo_filter(&self, cx: &mut Context<Self>) -> AnyElement {
        let label = self.repo.as_ref().map_or("All repos".to_string(), |slug| say::repo_name(slug).to_string());
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.choosing = !this.choosing;
            if this.choosing {
                this.menu.focus(window, cx);
            }
            cx.notify();
        });
        let menu = self.choosing.then(|| self.repo_menu(cx));
        let button =
            Button::new("choose-repo", label).quiet().after(Icon::ChevronDown).selected(self.choosing).on_click(toggle);
        with_menu(button, menu).into_any_element()
    }

    fn repo_menu(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let pick = |repo: Option<String>| {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.filter(repo.clone(), cx);
                    this.search.focus_handle(cx).focus(window, cx);
                });
            }
        };
        let hues = cx.colors().hues;
        let menu = Menu::new("repos")
            .width(240.)
            .keyboard(&self.menu)
            .item("All repos", pick(None))
            .checked(self.repo.is_none());
        let menu = self.repos.iter().fold(menu, |menu, (slug, count)| {
            let name = say::repo_name(slug).to_string();
            menu.item(name.clone(), pick(Some(slug.clone())))
                .lead(Dot::hue(hues.of(&name)))
                .detail(words::count(*count, "PR"))
                .checked(self.repo.as_ref() == Some(slug))
        });
        let close = cx.weak_entity();
        floating(Place::BelowRight, menu, move |window, cx| {
            let _ = close.update(cx, |this, cx| {
                this.choosing = false;
                this.search.focus_handle(cx).focus(window, cx);
                cx.notify();
            });
        })
    }

    /// The pull request of a link that is not in the list.
    fn pasted_card(pasted: &Pasted, cx: &mut Context<Self>) -> AnyElement {
        let place = format!("{} #{}", say::repo_name(&pasted.slug), pasted.number);
        let follow = cx.listener(|this, _: &ClickEvent, _, cx| this.follow(cx));
        let button = |label: &'static str| Button::new("watch", label).primary().key("Enter").on_click(follow);
        match &pasted.step {
            Step::Offered => NowCard::new("pasted", format!("{place} isn’t in your list"))
                .detail("Follow adds it here and opens it. No review starts on its own.")
                .child(button("Follow")),
            Step::Asked => {
                NowCard::new("pasted", format!("Looking up {place}")).detail("Gitea answers in a moment.").works()
            }
            Step::Failed(reason) => {
                NowCard::new("pasted", format!("{place} didn’t load")).detail(reason.clone()).child(button("Retry"))
            }
        }
        .small()
        .into_any_element()
    }

    fn line(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let line = match self.lines.get(index).cloned() {
            Some(Line::Group { name, count }) => board_title(name, Some(count), cx).into_any_element(),
            Some(Line::Pull(pull)) => self.pull(&pull, cx),
            Some(Line::Done { count }) => self.done(count, cx),
            Some(Line::End) | None => board_end().into_any_element(),
        };
        board_line(line).into_any_element()
    }

    fn done(&self, count: usize, cx: &mut Context<Self>) -> AnyElement {
        // A search opens the finished ones, so the title has nothing to fold.
        if !self.search.read(cx).value().trim().is_empty() {
            return board_title("Done", Some(count), cx).into_any_element();
        }
        let toggle = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.shows_done = !this.shows_done;
            this.refresh(cx);
        });
        let arrow = if self.shows_done { Icon::ChevronDown } else { Icon::ChevronRight };
        let count = words::thousands(count as u64);
        board_more(Button::new("done", format!("{count} done")).quiet().before(arrow).on_click(toggle))
            .into_any_element()
    }

    fn pull(&self, id: &PullId, cx: &mut Context<Self>) -> AnyElement {
        let replica = cx.replica();
        let Some(pull) = replica.pulls.get(id) else { return board_end().into_any_element() };
        let said = act::says(pull, cx);
        let joined = pull.review.joined.as_ref().filter(|_| !pull.mine);
        let inside = joined.and_then(|thread| replica.threads.get(thread)).map(words::thread_title);
        PullRow::new(format!("pull-{id}"), pull.author.clone(), pull.title.clone(), said.text)
            .asks(said.asks)
            .works(said.works)
            .place(format!("{} #{}", say::repo_name(&pull.slug), pull.number))
            .inside(inside.unwrap_or_default())
            .size(change_size(words::count(pull.files as usize, "file"), pull.added, pull.removed, cx))
            .age(say::age(cx.now(), pull.listed_at()))
            .selected(self.picked.as_ref() == Some(id))
            .on_click(go(Target::Review(id.clone())))
            .children(act::button(pull, cx))
            .into_any_element()
    }
}
