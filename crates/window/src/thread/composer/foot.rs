//! The line below the message: where a new thread works, what Claude may do, the model, and the button that sends.

use super::{Composer, ComposerEvent, MenuOpen, QueueMessage};
use crate::{client::Ask as _, keys, models, words};
use protocol::{Effort, Mode, Repo, RepoId, SendWhen};
use ui::prelude::*;

impl Composer {
    fn choices(&self, cx: &App) -> (Mode, Option<String>, Option<Effort>) {
        match self.thread.as_ref().and_then(|id| cx.replica().threads.get(id)) {
            Some(thread) => (
                thread.mode,
                thread.model.clone().or_else(|| cx.replica().settings.claude.model.clone()),
                thread.effort,
            ),
            None => (self.mode, self.model.clone(), self.effort),
        }
    }

    fn toggle_menu(&mut self, menu: MenuOpen, cx: &mut Context<Self>) {
        self.menu = (self.menu != Some(menu)).then_some(menu);
        cx.notify();
    }

    fn mode_menu(&self, selected: Mode, cx: &mut Context<Self>) -> Menu {
        let mut menu = Menu::new("modes").width(330.);
        for mode in Mode::ALL {
            let this = cx.weak_entity();
            menu = menu
                .item(words::mode(mode), move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.set_mode(mode, cx));
                })
                .detail(words::mode_detail(mode))
                .checked(mode == selected);
        }
        menu
    }

    fn model_menu(&self, selected: Option<&str>, effort: Option<Effort>, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let mut menu = Menu::new("models")
            .width(300.)
            .item(words::model(None), move |_, _, cx| {
                let _ = this.update(cx, |this, cx| this.set_model(None, cx));
            })
            .detail("From Claude Code settings")
            .checked(selected.is_none());
        let all = cx.replica().claude.models.clone();
        for model in models::offered(&all, selected, false) {
            let this = cx.weak_entity();
            let value = model.value.clone();
            menu = menu
                .item(model.name.clone(), move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.set_model(Some(value.clone()), cx));
                })
                .detail(model.text.clone())
                .checked(selected.is_some_and(|selected| model.is(selected)));
        }
        let efforts = std::iter::once(None).chain(models::efforts(selected, &all).into_iter().map(Some));
        for (at, level) in efforts.enumerate() {
            let this = cx.weak_entity();
            menu = menu
                .item(words::effort(level), move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| this.set_effort(level, cx));
                })
                .detail(words::effort_detail(level))
                .checked(level == effort);
            if at == 0 {
                menu = menu.apart();
            }
        }
        menu
    }

    fn repos_here<'a>(&self, cx: &'a App) -> Vec<&'a Repo> {
        let replica = cx.replica();
        let workspace = self.workspace.as_ref().and_then(|id| replica.workspaces.get(id));
        workspace.into_iter().flat_map(|workspace| &workspace.repos).filter_map(|id| replica.repos.get(id)).collect()
    }

    fn set_place(&mut self, repos: Vec<RepoId>, cx: &mut Context<Self>) {
        (self.repos, self.menu) = (repos, None);
        cx.notify();
    }

    fn place_name(&self, cx: &App) -> SharedString {
        match self.repos.as_slice() {
            [] => "Conversation".into(),
            [one] => cx.replica().repos.get(one).map(|repo| repo.name.clone()).unwrap_or_default().into(),
            all if all.len() == self.repos_here(cx).len() => "All repos".into(),
            some => words::count(some.len(), "repo").into(),
        }
    }

    fn place_menu(&self, cx: &mut Context<Self>) -> Menu {
        let this = cx.weak_entity();
        let to = |repos: Vec<RepoId>| {
            let this = this.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| this.set_place(repos.clone(), cx));
            }
        };
        let here = self.repos_here(cx);
        let mut menu = Menu::new("places").title("Where it goes").width(300.);
        menu = menu.item("Conversation", to(Vec::new())).icon(Icon::Message).detail("No code, no repo");
        menu = menu.checked(self.repos.is_empty());
        if here.len() > 1 {
            let all: Vec<_> = here.iter().map(|repo| repo.id.clone()).collect();
            let is_all = self.repos.len() == all.len();
            menu = menu.item("All repos", to(all)).icon(Icon::Layers).checked(is_all);
        }
        here.iter().fold(menu, |menu, repo| {
            let is_only = matches!(self.repos.as_slice(), [one] if *one == repo.id) && here.len() > 1;
            let is_picked = is_only || (here.len() == 1 && !self.repos.is_empty());
            let menu = menu.item(repo.name.clone(), to(vec![repo.id.clone()])).icon(Icon::Folder);
            menu.detail("Claude reads and changes this repo").checked(is_picked)
        })
    }

    pub fn foot(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (mode, model, effort) = self.choices(cx);
        let is_empty = self.is_blank(cx);
        let close = {
            let this = cx.weak_entity();
            move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |this, cx| {
                    this.menu = None;
                    cx.notify();
                });
            }
        };
        let toggle = |menu| cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_menu(menu, cx));
        let (to_place, to_mode, to_model) = (toggle(MenuOpen::Place), toggle(MenuOpen::Mode), toggle(MenuOpen::Model));
        let menu = match self.menu {
            Some(MenuOpen::Place) => Some(self.place_menu(cx)),
            Some(MenuOpen::Mode) => Some(self.mode_menu(mode, cx)),
            Some(MenuOpen::Model) => Some(self.model_menu(model.as_deref(), effort, cx)),
            None => None,
        };
        // The Ask window has room only under its composer.
        let place = if self.thread.is_none() { Place::Below } else { Place::Above };
        let mut menu = menu.map(|menu| floating(place, menu, close).into_any_element());
        let mut under = |here: MenuOpen, button: Button| {
            let menu = menu.take_if(|_| self.menu == Some(here));
            with_menu(button.quiet().after(Icon::ChevronDown), menu).into_any_element()
        };
        let model = models::name(model.as_deref(), &cx.replica().claude.models);
        let mut start = Vec::new();
        // A text that names a ticket goes to the page of the ticket.
        if self.thread.is_none() && !self.names {
            let glyph = if self.repos.is_empty() { Icon::Message } else { Icon::Folder };
            let place = Button::new("place", self.place_name(cx)).before(glyph).on_click(to_place);
            start.push(under(MenuOpen::Place, place));
        }
        start.push(under(MenuOpen::Mode, Button::new("mode", words::mode(mode)).on_click(to_mode)));
        let model = Button::new("model", words::model_and_effort(model, effort)).on_click(to_model);
        start.push(under(MenuOpen::Model, model));
        let attach = Button::icon("attach", Icon::Attach, "Attach file")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));
        // The round button sends the text, so the stop has its own place beside it.
        let stop = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ComposerEvent::Stop));
        let stop = (self.stops(cx) && !is_empty)
            .then(|| Button::icon("stop", Icon::Stop, "Stop Claude").quiet().on_click(stop).into_any_element());
        let end = [Some(attach.into_any_element()), stop, Some(self.sender(is_empty, cx).into_any_element())];
        message_foot(start, end.into_iter().flatten().collect()).into_any_element()
    }

    /// The button that stops Claude is in the message box.
    fn stops(&self, cx: &App) -> bool {
        self.thread.is_some() && self.is_working(cx) && !self.paused_above
    }

    fn sender(&self, is_empty: bool, cx: &mut Context<Self>) -> Button {
        let send = cx.listener(|this, _: &ClickEvent, window, cx| match this.names {
            true => cx.emit(ComposerEvent::OpenNamed),
            false => this.submit(SendWhen::Now, window, cx),
        });
        if self.thread.is_none() {
            let button = Button::new("send", if self.names { "Open" } else { "Send" }).primary().key("Enter");
            let write = cx.listener(|this, _: &ClickEvent, window, cx| this.focus_handle(cx).focus(window, cx));
            return if is_empty { button.on_click(write) } else { button.on_click(send) };
        }
        if self.stops(cx) && is_empty {
            let stop = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ComposerEvent::Stop));
            return Button::round("stop", Icon::Stop, "Stop Claude").at_rest(true).on_click(stop);
        }
        let button = Button::round("send", Icon::ArrowUp, "Send").at_rest(is_empty);
        let keys = keys::of::<QueueMessage>(cx);
        let waits = self.is_working(cx) && !keys.is_empty();
        button.when(waits, |button| button.tip(format!("Send now, {keys} after the turn"))).on_click(send)
    }
}
