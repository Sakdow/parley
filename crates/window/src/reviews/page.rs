//! The page of a pull request: its head, its tabs, and beside them the conversation about it.

use super::act;
use crate::{
    client::{Ask as _, News},
    go::{self, LaunchReview, Target, TogglePanel, ToggleThread, run},
    keys,
    panel::{
        Owner, Panel,
        pull::{CONTEXT, NextFile, OpenMenu, PreviousFile, PullPanel, SendReview, Visited, join_menu, workspace_of},
    },
    thread::{BesideReview, ThreadView},
    words,
};
use protocol::{
    Attachment, Command, Origin, Pull, PullId, PullState, ReviewPhase, ReviewStand, ThreadId, replica::Touch,
};
use ui::prelude::*;

/// Under this width of the window, the conversation takes the place of the tree of the files.
const TIGHT: f32 = 1080.;
const MENU: f32 = 304.;
const BESIDE: BesideReview = BesideReview {
    hint: "Ask about this PR",
    silent: "Ask about the change, a line or a comment. Nothing of it goes to Gitea.",
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Closed,
    Beside,
    /// The conversation has all the width.
    Wide,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Shown {
    More,
    Join,
}

pub struct ReviewPage {
    pull: PullId,
    /// The pull request, and what a link of the conversation opens in its place.
    panel: Entity<Panel>,
    /// The review has a conversation once Claude read it or the user asked something.
    thread: Option<Entity<ThreadView>>,
    side: Side,
    menu: OpenMenu<Shown>,
    /// What the user asked before the conversation exists.
    waits: Option<Vec<Attachment>>,
    /// The answers of Claude that the user saw. `None` until the conversation is here.
    heard: Option<usize>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ReviewPage {
    pub fn new(pull: PullId, window: &mut Window, cx: &mut App) -> Entity<Self> {
        let panel = Panel::new(Owner::Pull(pull.clone()), window, cx);
        cx.new(|cx| {
            let client = cx.client();
            let mut subscriptions = vec![
                cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| match news {
                    News::Loaded => this.refresh(window, cx),
                    News::Touch(Touch::Pull(pull)) if *pull == this.pull => this.refresh(window, cx),
                    // The pager counts the others.
                    News::Touch(Touch::Pull(_) | Touch::Shell) => cx.notify(),
                    News::Touch(Touch::Thread(thread)) if this.side == Side::Closed && this.has(thread, cx) => {
                        cx.notify();
                    }
                    _ => {}
                }),
                cx.observe(&panel, |_, _, cx| cx.notify()),
            ];
            if let Some(view) = panel.read(cx).pull(&pull) {
                subscriptions.push(cx.observe(&view, |_, _, cx| cx.notify()));
                subscriptions.push(cx.subscribe_in(&view, window, |this, _, _: &Visited, window, cx| {
                    this.panel.update(cx, |panel, cx| panel.show_pull(window, cx));
                }));
            }
            let (menu, focus) = (OpenMenu::new(cx), cx.focus_handle());
            let mut this = Self {
                pull,
                panel,
                thread: None,
                side: Side::Closed,
                menu,
                waits: None,
                heard: None,
                focus,
                _subscriptions: subscriptions,
            };
            this.refresh(window, cx);
            this
        })
    }

    pub fn id(&self) -> &PullId {
        &self.pull
    }

    /// The user wrote something in the page or in its conversation, and did not send it.
    pub fn is_written(&self, cx: &App) -> bool {
        let talks = |thread: &Entity<ThreadView>| !thread.read(cx).composer.read(cx).is_blank(cx);
        self.waits.is_some()
            || self.view(cx).is_some_and(|view| view.read(cx).is_written(cx))
            || self.thread.as_ref().is_some_and(talks)
    }

    /// The conversation, if it is on the screen.
    pub fn talk(&self) -> Option<&Entity<ThreadView>> {
        self.thread.as_ref().filter(|_| self.side != Side::Closed)
    }

    fn shown<'a>(&self, cx: &'a App) -> Option<&'a Pull> {
        cx.replica().pulls.get(&self.pull)
    }

    fn view(&self, cx: &App) -> Option<Entity<PullPanel>> {
        self.panel.read(cx).pull(&self.pull)
    }

    fn with_view(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut PullPanel, &mut Context<PullPanel>)) {
        if let Some(view) = self.view(cx) {
            view.update(cx, act);
        }
    }

    /// The conversation starts with the first pass or the first question, and a pass from scratch makes a new one.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let thread = self.shown(cx).and_then(|pull| pull.review.thread.clone());
        if self.thread.as_ref().map(|view| view.read(cx).id()) != thread.as_ref() {
            self.thread = thread.map(|thread| {
                let view = ThreadView::new(thread, window, cx);
                view.update(cx, |view, cx| view.set_review(BESIDE, cx));
                view
            });
        }
        if let (Some(waits), Some(thread)) = (self.waits.take_if(|_| self.thread.is_some()), self.thread.clone()) {
            for attachment in waits {
                let composer = thread.read(cx).composer.clone();
                composer.update(cx, |composer, cx| composer.attach(attachment, cx));
            }
            let side = if self.side == Side::Closed { Side::Beside } else { self.side };
            self.turn(side, window, cx);
        }
        cx.notify();
    }

    fn has(&self, thread: &ThreadId, cx: &App) -> bool {
        self.thread.as_ref().is_some_and(|view| view.read(cx).id() == thread)
    }

    /// What the user asked in the conversation, and the answers that came. The passes of the review do not count.
    fn asked(&self, cx: &App) -> Option<(usize, usize)> {
        let thread = self.thread.as_ref()?.read(cx).id();
        let turns = &cx.replica().open.get(thread)?.turns;
        let asked = turns.values().filter(|turn| turn.origin == Origin::You);
        Some((asked.clone().count(), asked.filter(|turn| turn.ended_at.is_some()).count()))
    }

    /// `1 answer` that the user did not see. An open conversation shows them all.
    fn unheard(&mut self, cx: &App) -> usize {
        let Some((_, answers)) = self.asked(cx) else { return 0 };
        if self.side != Side::Closed {
            self.heard = Some(answers);
        }
        answers.saturating_sub(*self.heard.get_or_insert(answers))
    }

    fn turn(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        self.side = side;
        match self.talk().cloned() {
            Some(thread) => thread.focus_handle(cx).focus(window, cx),
            None => self.focus_handle(cx).focus(window, cx),
        }
        cx.notify();
    }

    /// Opens the conversation with the keyboard in its message. The first question makes it.
    pub fn ask(&mut self, attachment: Option<Attachment>, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread.is_none() {
            let Some(workspace) = workspace_of(&self.pull, cx) else {
                return go::tell("Add a workspace first", None, window, cx);
            };
            self.waits.get_or_insert_default().extend(attachment);
            return cx.command(Command::TalkReview { pull: self.pull.clone(), workspace });
        }
        self.waits = Some(attachment.into_iter().collect());
        self.refresh(window, cx);
    }

    /// The key of the panel closes a file that is over the pull request, then it opens or closes the conversation.
    pub fn toggle_talk(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.panel.read(cx).shows_pull() {
            self.panel.update(cx, |panel, cx| panel.show_pull(window, cx));
            return self.panel.focus_handle(cx).focus(window, cx);
        }
        match self.side {
            Side::Closed => self.ask(None, window, cx),
            Side::Beside | Side::Wide => self.turn(Side::Closed, window, cx),
        }
    }

    pub fn toggle_wide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.side {
            Side::Closed => {
                self.side = Side::Wide;
                self.ask(None, window, cx);
            }
            Side::Beside => self.turn(Side::Wide, window, cx),
            Side::Wide => self.turn(Side::Beside, window, cx),
        }
    }

    /// Shows a line of the pull request, or a file of its repository over it.
    pub fn show(&mut self, target: Target, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.side == Side::Wide {
            self.side = Side::Beside;
        }
        self.panel.update(cx, |panel, cx| panel.show(target, true, window, cx));
        if focus {
            self.panel.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    pub fn launch(&mut self, fresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.with_view(cx, |view, cx| view.launch_again(fresh, window, cx));
    }

    fn toggle_menu(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.menu.toggle(shown, window, cx);
        cx.notify();
    }

    fn close(&mut self, _: &go::Close, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.close(window, cx) { cx.notify() } else { cx.propagate() }
    }

    fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(at), order) = self.place(cx) else { return };
        let next = if back { at.checked_sub(1) } else { Some(at + 1) };
        if let Some(next) = next.and_then(|next| order.get(next)) {
            window.dispatch_action(Box::new(go::Go(Target::Review(next.clone()))), cx);
        }
    }

    /// Where the pull request is among those of the list.
    fn place(&self, cx: &App) -> (Option<usize>, Vec<PullId>) {
        let order: Vec<_> = cx.replica().pulls_in_order().into_iter().map(|pull| pull.id.clone()).collect();
        (order.iter().position(|pull| *pull == self.pull), order)
    }

    fn head(&mut self, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let is_open = self.side != Side::Closed;
        let has_asked = self.asked(cx).is_some_and(|(asked, _)| asked > 0);
        let unheard = Some(self.unheard(cx)).filter(|count| *count > 0);
        let name = if has_asked { "Conversation" } else { "Ask Claude" };
        let chip = SubjectChip::new("ask-claude", Icon::Message, name)
            .detail(unheard.map(|count| words::count(count, "answer")))
            .key(keys::of::<TogglePanel>(cx))
            .lit(is_open)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| match this.side {
                Side::Closed => this.ask(None, window, cx),
                Side::Beside | Side::Wide => this.turn(Side::Closed, window, cx),
            }));
        let (at, order) = self.place(cx);
        let pager = (order.len() > 1).then(|| {
            let this = cx.weak_entity();
            Pager::new("review-pager", "PR", at, order.len()).on_step(move |back, window, cx| {
                let _ = this.update(cx, |this, cx| this.step(back, window, cx));
            })
        });
        let toggle = cx.listener(|this, _: &ClickEvent, window, cx| this.toggle_menu(Shown::More, window, cx));
        let more = Button::icon("review-more", Icon::More, "More")
            .quiet()
            .selected(self.menu.is(&Shown::More) || self.menu.is(&Shown::Join))
            .on_click(toggle);
        SubjectHead::new(WorkMark::review(pull.author.clone()).size(32.), pull.title.clone())
            .facts(facts(pull, self.view(cx).is_some_and(|view| view.read(cx).is_merging(cx)), cx))
            .child(chip)
            .child(pull_ways(pager, with_menu(more, self.open_menu(pull, cx))))
            .into_any_element()
    }

    fn open_menu(&self, pull: &Pull, cx: &mut Context<Self>) -> Option<AnyElement> {
        let this = cx.weak_entity();
        let close = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.menu.close(window, cx);
                cx.notify();
            });
        };
        let menu = if self.menu.is(&Shown::More) {
            self.more(pull, cx)
        } else if self.menu.is(&Shown::Join) {
            join_menu(&self.pull, pull.number, close.clone(), cx)
        } else {
            return None;
        };
        Some(floating(Place::BelowRight, menu.keyboard(self.menu.focus()), close).into_any_element())
    }

    /// What the user does from time to time.
    fn more(&self, pull: &Pull, cx: &mut Context<Self>) -> Menu {
        let stand = cx.replica().stand_of_review(pull);
        let id = pull.id.clone();
        let menu = Menu::new("review-menu").width(MENU);
        let menu = match pull.review.joined {
            Some(_) => {
                menu.item("Detach from its work", send(Command::DetachReview { pull: id.clone() }, cx)).icon(Icon::Link)
            }
            None => {
                let join = cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.toggle_menu(Shown::Join, window, cx);
                });
                menu.item("Add to a work", join).icon(Icon::Link)
            }
        };
        let url = pull.url.clone();
        let copy = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.menu.close(window, cx);
            cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
            go::tell("Link copied", None, window, cx);
        });
        let mut menu = menu.item("Copy the link", copy).icon(Icon::Copy);
        for pass in passes(pull, &stand) {
            menu = match pass {
                Pass::Alone => {
                    let write = cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.menu.close(window, cx);
                        this.with_view(cx, |view, cx| view.write_alone(window, cx));
                    });
                    menu.item("Write my own review", write).icon(Icon::Edit).detail("Without Claude")
                }
                Pass::Again => menu
                    .item("Review again", launch(false, cx))
                    .icon(Icon::Refresh)
                    .detail("Claude starts from the last review")
                    .key(keys::of::<LaunchReview>(cx)),
                Pass::Fresh => menu
                    .item("Start from scratch", launch(true, cx))
                    .icon(Icon::Eye)
                    .detail("New conversation, sent comments stay"),
                Pass::Own => menu
                    .item("Review it with Claude", launch(false, cx))
                    .icon(Icon::Eye)
                    .detail("Before the others do")
                    .key(keys::of::<LaunchReview>(cx)),
            };
        }
        if pull.is_followed() {
            menu = menu.item("Stop following", send(Command::UnwatchPull { pull: id.clone() }, cx)).icon(Icon::Close);
        }
        if pull.mine && pull.is_open() {
            menu = menu.apart().item("Close the PR", send(Command::ClosePull { pull: id }, cx)).icon(Icon::Halt);
        }
        menu
    }

    /// The conversation, after what Claude did in the review.
    fn beside(&self, thread: &Entity<ThreadView>, pull: &Pull, cx: &mut Context<Self>) -> AnyElement {
        let is_wide = self.side == Side::Wide;
        let (glyph, name) =
            if is_wide { (Icon::Shrink, "Show the PR") } else { (Icon::Expand, "Only the conversation") };
        let wide = Button::icon("talk-wide", glyph, name).key(keys::of::<ToggleThread>(cx)).on_click(run(ToggleThread));
        let close = cx.listener(|this, _: &ClickEvent, window, cx| this.turn(Side::Closed, window, cx));
        let close = Button::icon("talk-close", Icon::Close, "Close the conversation")
            .key(keys::of::<TogglePanel>(cx))
            .on_click(close);
        let past = said_before(pull, cx).map(|(text, works)| {
            let c = cx.colors();
            let mark = match works {
                true => Waves::new().into_any_element(),
                false => icon(Icon::Eye).size(px(size::ICON_SMALL)).text_color(c.text_faint).into_any_element(),
            };
            let open = cx.listener(|this, _: &ClickEvent, window, cx| {
                if this.side == Side::Wide {
                    this.side = Side::Beside;
                }
                this.with_view(cx, |view, cx| view.show_reading(window, cx));
                cx.notify();
            });
            way_line(mark, text, cx).id("talk-past").test_support().on_click(open).into_any_element()
        });
        let talk = AnyView::from(thread.clone()).cached(StyleRefinement::default().size_full());
        talk_side([wide.into_any_element(), close.into_any_element()], past, talk, cx).into_any_element()
    }
}

/// A choice of the menu that sends a command.
fn send(command: Command, cx: &mut Context<ReviewPage>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.menu.close(window, cx);
        cx.command(command.clone());
        cx.notify();
    })
}

fn launch(fresh: bool, cx: &mut Context<ReviewPage>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |this, _: &ClickEvent, window, cx| {
        this.menu.close(window, cx);
        this.launch(fresh, window, cx);
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pass {
    /// The user writes the review without Claude.
    Alone,
    Again,
    Fresh,
    /// The user is the author.
    Own,
}

/// The passes that the menu offers for this moment of the review.
fn passes(pull: &Pull, stand: &ReviewStand) -> Vec<Pass> {
    let can_start = matches!(stand.phase, ReviewPhase::Choosing | ReviewPhase::Sent) && stand.is_read;
    match (pull.mine, stand.phase) {
        (_, ReviewPhase::Reading | ReviewPhase::Leaving) => Vec::new(),
        (true, _) if pull.is_open() && !stand.is_read => vec![Pass::Own],
        _ if can_start && pull.is_open() => vec![Pass::Again, Pass::Fresh],
        (false, ReviewPhase::New) if pull.is_open() => vec![Pass::Alone],
        _ => Vec::new(),
    }
}

/// `Reviewed it in 7 min, 3 comments`. With `true`, Claude still reads.
fn said_before(pull: &Pull, cx: &App) -> Option<(String, bool)> {
    let replica = cx.replica();
    let stand = replica.stand_of_review(pull);
    if stand.phase == ReviewPhase::Reading {
        return Some(("Claude reads it".into(), true));
    }
    if !stand.is_read {
        return None;
    }
    let pass = replica.pass_of(pull);
    let time = pass.and_then(|pass| Some(words::brief(words::between(pass.started_at, pass.ended_at?))));
    let read = time.map_or_else(|| "Reviewed it".to_string(), |time| format!("Reviewed it in {time}"));
    let found = if stand.found == 0 { "no comment".into() } else { words::count(stand.found, "comment") };
    Some((format!("{read}, {found}"), false))
}

fn facts(pull: &Pull, is_merging: bool, cx: &mut Context<ReviewPage>) -> Vec<SubjectFact> {
    let violet = cx.colors().hues.violet;
    let (state, dot) = match pull.state {
        PullState::Merged if !is_merging => ("Merged", Dot::hue(violet)),
        PullState::Closed => ("Closed", Dot::new(Tone::Bad)),
        PullState::Open if pull.draft => ("Draft", Dot::new(Tone::Faint)),
        PullState::Open | PullState::Merged => ("Open", Dot::new(Tone::Good)),
    };
    let open = |url: &str| {
        let url = url.to_string();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| cx.open_url(&url)
    };
    let branch = pull.head.branch.clone();
    let copy = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        cx.write_to_clipboard(ClipboardItem::new_string(branch.clone()));
        go::tell("Branch copied", None, window, cx);
    };
    let opened = words::date(pull.created_at, cx.zone());
    let who = if pull.mine { "You".to_string() } else { act::name(&pull.author) };
    let repo = super::say::repo_name(&pull.slug);
    vec![
        SubjectFact::new("fact-state", state).dot(dot).tip("Open in Gitea").on_click(open(&pull.url)),
        SubjectFact::new("fact-repo", format!("{repo} #{}", pull.number))
            .icon(Icon::Pull)
            .tip("Open in Gitea")
            .on_click(open(&pull.url)),
        SubjectFact::new("fact-author", format!("{who} opened it on {opened}")).icon(Icon::People),
        SubjectFact::new("fact-branch", format!("{} into {}", pull.head.branch, pull.base.branch))
            .icon(Icon::Branch)
            .tip("Copy the branch")
            .on_click(copy),
    ]
}

impl Focusable for ReviewPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.panel.focus_handle(cx)
    }
}

impl Render for ReviewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.review").entered();
        let pull = self.shown(cx).cloned();
        let narrow = self.side == Side::Beside && f32::from(window.viewport_size().width) < TIGHT;
        let view = self.view(cx);
        if let Some(view) = &view {
            view.update(cx, |view, cx| view.set_narrow(narrow, cx));
        }
        let shows_pull = self.panel.read(cx).shows_pull();
        let mut heads = Vec::new();
        if let Some(pull) = &pull {
            heads.push(self.head(pull, cx));
            let tabs = view.as_ref().and_then(|view| view.update(cx, |view, cx| view.tabs(false, !shows_pull, cx)));
            heads.extend(tabs.map(IntoElement::into_any_element));
        }
        let full = || StyleRefinement::default().size_full();
        // The page draws the head of the pull request. Another subject comes with its own.
        let main = match view.filter(|_| shows_pull) {
            Some(view) => AnyView::from(view).cached(full()).into_any_element(),
            None => AnyView::from(self.panel.clone()).cached(full()).into_any_element(),
        };
        let talk = self.talk().cloned().zip(pull.as_ref());
        let talk = talk.map(|(thread, pull)| self.beside(&thread, pull, cx));
        let parts = match (talk, self.side) {
            (Some(talk), Side::Wide) => BesideTalk::Talk(talk),
            (Some(talk), _) => BesideTalk::Both { talk, page: main },
            (None, _) => BesideTalk::Page(main),
        };
        let name = pull.map(|pull| format!("PR #{}", pull.number)).unwrap_or_default();
        let body = beside_talk(parts, window, cx);
        subject_page("review-page", name, &self.focus, heads, body)
            .key_context(CONTEXT)
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(|this, _: &SendReview, window, cx| {
                this.with_view(cx, |view, cx| view.check_or_send(window, cx));
            }))
            .on_action(cx.listener(|this, _: &NextFile, window, cx| {
                this.with_view(cx, |view, cx| view.walk_files(false, window, cx));
            }))
            .on_action(cx.listener(|this, _: &PreviousFile, window, cx| {
                this.with_view(cx, |view, cx| view.walk_files(true, window, cx));
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Round, fixtures};
    use std::prelude::v1::test;

    #[test]
    fn the_menu_offers_what_fits_the_review() {
        let offered = |mine: bool, phase: ReviewPhase, is_read: bool| {
            let pull = Pull { mine, ..fixtures::pull("p") };
            passes(&pull, &ReviewStand { phase, is_read, round: Round::default(), found: 0, is_over: false })
        };
        assert_eq!(offered(false, ReviewPhase::New, false), [Pass::Alone]);
        assert_eq!(offered(false, ReviewPhase::Sent, true), [Pass::Again, Pass::Fresh]);
        assert_eq!(offered(false, ReviewPhase::Reading, true), []);
        assert_eq!(offered(true, ReviewPhase::New, false), [Pass::Own]);
    }
}
