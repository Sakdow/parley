//! The terminals of a repository.

mod boxes;
mod cells;
mod grid;
pub mod input;
mod screen;
mod select;
mod sessions;

use super::PanelTab;
use crate::client::{Ask as _, News};
use protocol::{Live, RepoId, TerminalId};
use screen::{ScreenEvent, ScreenView};
use sessions::Sessions;
use ui::prelude::*;

const LIST: f32 = 148.;

pub struct TerminalPanel {
    repo: Option<RepoId>,
    open: Option<(TerminalId, Entity<ScreenView>, Subscription)>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TerminalPanel {
    pub fn new(repo: Option<RepoId>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let sessions = Sessions::global(cx);
            let client = cx.client();
            let subscriptions = vec![
                cx.observe_in(&sessions, window, |this: &mut Self, _, window, cx| this.follow(window, cx)),
                cx.subscribe(&client, |_, _, news, cx| {
                    if let News::Live(live) = news
                        && matches!(**live, Live::TerminalClosed { .. })
                    {
                        cx.notify();
                    }
                }),
            ];
            let mut this = Self { repo, open: None, focus: cx.focus_handle(), _subscriptions: subscriptions };
            if let Some(repo) = this.repo.clone() {
                let first = sessions.read(cx).of(&repo).next().map(|session| session.id.clone());
                let id = first.unwrap_or_else(|| sessions.update(cx, |sessions, cx| sessions.add(repo, cx)));
                this.select(id, window, cx);
            }
            this
        })
    }

    fn select(&mut self, id: TerminalId, window: &mut Window, cx: &mut Context<Self>) {
        let view = ScreenView::new(id.clone(), window, cx);
        let relaunch = cx.subscribe_in(&view, window, |this, _, ScreenEvent::Relaunch, window, cx| {
            this.relaunch(window, cx);
        });
        self.open = Some((id, view, relaunch));
        cx.notify();
    }

    fn pick(&mut self, id: TerminalId, window: &mut Window, cx: &mut Context<Self>) {
        self.select(id, window, cx);
        self.focus_handle(cx).focus(window, cx);
    }

    /// Another view closed or replaced the terminal that shows here.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sessions = Sessions::global(cx);
        let list: Vec<TerminalId> =
            self.repo.iter().flat_map(|repo| sessions.read(cx).of(repo)).map(|session| session.id.clone()).collect();
        if self.open.as_ref().is_some_and(|(id, ..)| !list.contains(id)) {
            self.open = None;
            if let Some(last) = list.last().cloned() {
                self.select(last, window, cx);
            }
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else { return };
        let id = Sessions::global(cx).update(cx, |sessions, cx| sessions.add(repo, cx));
        self.pick(id, window, cx);
    }

    /// The button of a place that has no room for words.
    pub fn plus(&self, cx: &mut Context<Self>) -> Option<Button> {
        self.repo.as_ref()?;
        let add = cx.listener(|this, _: &ClickEvent, window, cx| this.add(window, cx));
        Some(Button::icon("new-terminal", Icon::Plus, "Nouveau terminal").small().on_click(add))
    }

    fn relaunch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((old, ..)) = &self.open else { return };
        let old = old.clone();
        let id = Sessions::global(cx).update(cx, |sessions, cx| sessions.replace(&old, cx));
        self.pick(id, window, cx);
    }

    fn close(&mut self, id: &TerminalId, cx: &mut Context<Self>) {
        Sessions::global(cx).update(cx, |sessions, cx| sessions.close(id, cx));
    }

    fn ended(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, ..) = self.open.as_ref()?;
        let code = cx.live().terminals.get(id)?.ended?;
        let c = *cx.colors();
        let (tone, text) = match code {
            Some(0) => (Tone::Good, "Le shell est fermé".to_string()),
            Some(code) => (Tone::Bad, format!("Le shell est fermé avec le code {code}")),
            None => (Tone::Bad, "Le shell s’est arrêté".to_string()),
        };
        let relaunch = cx.listener(|this, _: &ClickEvent, window, cx| this.relaunch(window, cx));
        Some(
            div()
                .row()
                .flex_none()
                .gap(px(8.))
                .h(px(36.))
                .pl(px(16.))
                .pr(px(8.))
                .border_t_1()
                .border_color(c.line)
                .child(Dot::new(tone))
                .child(div().fill().truncate().text_color(c.text_soft).child(text))
                .child(Button::new("relaunch", "Relancer").small().key("Entrée").on_click(relaunch))
                .into_any_element(),
        )
    }

    /// Only with two terminals or more.
    fn list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let repo = self.repo.as_ref()?;
        let sessions = Sessions::global(cx);
        let list: Vec<TerminalId> = sessions.read(cx).of(repo).map(|session| session.id.clone()).collect();
        if list.len() < 2 {
            return None;
        }
        let c = *cx.colors();
        let open = self.open.as_ref().map(|(id, ..)| id.clone());
        let rows = list.into_iter().enumerate().map(|(index, id)| {
            let screen = cx.live().terminals.get(&id);
            let title =
                screen.and_then(|screen| screen.title.clone()).unwrap_or_else(|| format!("Shell {}", index + 1));
            let failed = screen.and_then(|screen| screen.ended).is_some_and(|code| code != Some(0));
            let selected = open.as_ref() == Some(&id);
            let pick = {
                let id = id.clone();
                cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(id.clone(), window, cx))
            };
            let close = cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.close(&id, cx);
            });
            let start = if failed {
                Dot::new(Tone::Bad).into_any_element()
            } else {
                icon(Icon::Terminal).size(px(size::ICON_SMALL)).text_color(c.text_faint).into_any_element()
            };
            div().group("shell").child(
                Row::new(("shell", index))
                    .name(title.clone())
                    .selected(selected)
                    .min_h(px(size::BUTTON_SMALL))
                    .px(px(6.))
                    .start(div().w(px(size::ICON_SMALL)).flex().justify_center().child(start))
                    .child(div().fill().truncate().child(title))
                    .end(
                        div()
                            .when(!selected, |el| el.invisible().group_hover("shell", |s| s.visible()))
                            .child(Button::icon(("close-shell", index), Icon::Close, "Fermer").small().on_click(close)),
                    )
                    .on_click(pick),
            )
        });
        Some(
            div()
                .id("shells")
                .col()
                .flex_none()
                .w(px(LIST))
                .h_full()
                .p(px(4.))
                .gap(px(1.))
                .border_l_1()
                .border_color(c.line)
                .overflow_y_scroll()
                .children(rows.collect::<Vec<_>>())
                .into_any_element(),
        )
    }
}

impl PanelTab for TerminalPanel {
    fn actions(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.repo.is_none() {
            return Vec::new();
        }
        let add = cx.listener(|this, _: &ClickEvent, window, cx| this.add(window, cx));
        vec![Button::new("new-terminal", "Nouveau terminal").small().on_click(add).into_any_element()]
    }
}

impl Focusable for TerminalPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.open.as_ref().map_or_else(|| self.focus.clone(), |(_, view, _)| view.focus_handle(cx))
    }
}

impl Render for TerminalPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.open {
            Some((_, view, _)) => div().flex_1().min_h_0().child(view.clone()).into_any_element(),
            None if self.repo.is_none() => Empty::new(
                Icon::Terminal,
                "Aucun repo dans ce fil",
                "Un terminal s’ouvre dans le dossier d’un repo. Ajoute un repo à ce fil.",
            )
            .into_any_element(),
            None => Empty::new(Icon::Terminal, "Aucun terminal ouvert", "")
                .child(
                    Button::new("first-terminal", "Ouvrir un terminal")
                        .before(Icon::Plus)
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.add(window, cx))),
                )
                .into_any_element(),
        };
        div()
            .track_focus(&self.focus)
            .flex()
            .size_full()
            .child(div().col().fill().h_full().child(content).children(self.ended(cx)))
            .children(self.list(cx))
    }
}
