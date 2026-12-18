//! What opens under the code: the problems, the places of a name, a terminal, the program that stops.

use super::{Scope, Wish, debug::Debugger, server, text};
use crate::{
    client::{Ask as _, News},
    panel::terminal::TerminalPanel,
    words,
};
use protocol::{Level, Live, Place as Spot, Problem, RepoId};
use std::{collections::HashSet, ops::Range, rc::Rc};
use ui::prelude::*;

const BAR: f32 = 33.;
const ROW: f32 = 26.;
/// The room for the body: the first view, then the limits of a drag.
const BODY: f32 = 176.;
const LEAST: f32 = 96.;
const MOST: f32 = 560.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Problems,
    References,
    Terminal,
    Debug,
}

pub struct Found {
    word: String,
    places: Vec<Spot>,
    files: usize,
}

pub struct Drawer {
    scope: Rc<Scope>,
    open: Option<Tab>,
    height: f32,
    /// The pointer and the height at the start of a drag.
    drag: Option<(Pixels, f32)>,
    problems: Vec<Problem>,
    found: Option<Found>,
    terminal: Option<Entity<TerminalPanel>>,
    debugger: Entity<Debugger>,
    /// The repository and the language of the file on the screen.
    repo: Option<RepoId>,
    language: Option<&'static str>,
    /// The language server of this file.
    server: Option<&'static str>,
    /// The row of the keyboard, after the first arrow.
    cursor: Option<usize>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Wish> for Drawer {}

impl Drawer {
    pub fn new(scope: Rc<Scope>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let client = cx.client();
            let debugger = Debugger::new(scope.clone(), cx);
            let subscriptions = vec![
                cx.subscribe_in(&client, window, |this: &mut Self, _, news, window, cx| match news {
                    News::Live(live) => match &**live {
                        Live::Problems { .. } => this.read(cx),
                        Live::Language(server) if Some(&server.repo) == this.repo.as_ref() => cx.notify(),
                        Live::Debug { repo, state } if this.scope.repos.contains(repo) => {
                            if state.stopped.is_some() && this.open != Some(Tab::Debug) {
                                this.show(Tab::Debug, window, cx);
                            }
                            cx.notify();
                        }
                        _ => {}
                    },
                    News::Loaded => this.read(cx),
                    _ => {}
                }),
                cx.subscribe(&debugger, |_, _, wish: &Wish, cx| cx.emit(wish.clone())),
            ];
            let mut this = Self {
                repo: scope.repos.first().cloned(),
                scope,
                open: None,
                height: BODY,
                drag: None,
                problems: Vec::new(),
                found: None,
                terminal: None,
                debugger,
                language: None,
                server: None,
                cursor: None,
                scroll: UniformListScrollHandle::new(),
                focus: cx.focus_handle(),
                _subscriptions: subscriptions,
            };
            this.read(cx);
            this
        })
    }

    pub fn height(&self) -> f32 {
        BAR + if self.open.is_some() { self.height } else { 0. }
    }

    pub fn open_tab(&self) -> Option<Tab> {
        self.open
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let known = cx.live().problems.iter().filter(|((repo, _), _)| self.scope.repos.contains(repo));
        let mut problems: Vec<Problem> = known.flat_map(|(_, problems)| problems.iter().cloned()).collect();
        problems.sort_by(|a, b| {
            let key = |problem: &Problem| (problem.level, problem.place.path.clone(), problem.place.line);
            key(a).cmp(&key(b))
        });
        if problems != self.problems {
            self.problems = problems;
            cx.notify();
        }
    }

    pub fn about(&mut self, repo: Option<RepoId>, file: Option<&str>, cx: &mut Context<Self>) {
        let (language, server) = (file.map(text::language), file.and_then(text::server));
        if (self.language, self.server) != (language, server) || (repo.is_some() && self.repo != repo) {
            (self.language, self.server) = (language, server);
            self.repo = repo.or(self.repo.take());
            cx.notify();
        }
    }

    pub fn find(&mut self, word: String, places: Vec<Spot>, window: &mut Window, cx: &mut Context<Self>) {
        let files = places.iter().map(|place| (&place.repo, &place.path)).collect::<HashSet<_>>().len();
        self.found = Some(Found { word, places, files });
        self.show(Tab::References, window, cx);
        self.focus.focus(window, cx);
    }

    pub fn show(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if tab == Tab::Terminal && self.terminal.is_none() {
            self.terminal = Some(TerminalPanel::new(self.repo.clone(), window, cx));
        }
        self.open = Some(tab);
        self.cursor = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn pick(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if self.open == Some(tab) {
            return self.close(cx);
        }
        self.show(tab, window, cx);
        self.focus_handle(cx).focus(window, cx);
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    fn places(&self) -> usize {
        match self.open {
            Some(Tab::Problems) => self.problems.len(),
            Some(Tab::References) => self.found.as_ref().map_or(0, |found| found.places.len()),
            _ => 0,
        }
    }

    fn open_place(&mut self, index: usize, cx: &mut Context<Self>) {
        let place = match self.open {
            Some(Tab::Problems) => self.problems.get(index).map(|problem| &problem.place),
            _ => self.found.as_ref().and_then(|found| found.places.get(index)),
        };
        self.cursor = Some(index);
        if let Some(place) = place {
            let at = Some((place.line, place.column));
            cx.emit(Wish::File { repo: place.repo.clone(), path: place.path.clone(), at });
        }
        cx.notify();
    }

    fn press(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.places();
        let to = match event.keystroke.key.as_str() {
            "up" => self.cursor.map_or(0, |cursor| cursor.saturating_sub(1)),
            "down" => self.cursor.map_or(0, |cursor| cursor + 1),
            "home" => 0,
            "end" => count,
            "enter" if count > 0 => return self.open_place(self.cursor.unwrap_or(0), cx),
            _ => return,
        };
        if count > 0 {
            let to = to.min(count - 1);
            self.cursor = Some(to);
            self.scroll.scroll_to_item(to, ScrollStrategy::Nearest);
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn tab(&self, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let on = self.open == Some(tab);
        let errors = self.problems.iter().any(|problem| problem.level == Level::Error);
        let (id, name, count) = match tab {
            Tab::Problems => ("problems", "Problèmes", Some(self.problems.len())),
            Tab::References => ("references", "Références", self.found.as_ref().map(|found| found.places.len())),
            Tab::Terminal => ("terminal", "Terminal", None),
            Tab::Debug => ("debug", "Débogage", None),
        };
        let bad = tab == Tab::Problems && errors;
        div()
            .id(id)
            .test_support()
            .role(accesskit::Role::Tab)
            .aria_label(name)
            .aria_selected(on)
            .tab_index(0)
            .row()
            .flex_none()
            .gap(px(5.))
            .h(px(24.))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .border_1()
            .border_color(c.active.opacity(0.))
            .cursor_pointer()
            .type_small()
            .text_color(if on { c.text } else { c.text_soft })
            .when_else(on, |el| el.bg(c.active), |el| el.hover(move |s| s.bg(c.hover).text_color(c.text)))
            .focus_visible(move |s| s.border_color(c.link))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(tab, window, cx)))
            .child(name)
            .children(
                count
                    .map(|count| div().text_color(if bad { c.removed } else { c.text_faint }).child(count.to_string())),
            )
            .into_any_element()
    }

    fn bar(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let mut tabs = vec![Tab::Problems, Tab::References, Tab::Terminal];
        if self.debugger.read(cx).is_on(cx) {
            tabs.push(Tab::Debug);
        }
        let tabs: Vec<AnyElement> = tabs.into_iter().map(|tab| self.tab(tab, cx)).collect();
        let terminal = self.terminal.as_ref().filter(|_| self.open == Some(Tab::Terminal));
        let plus = terminal.and_then(|terminal| terminal.update(cx, |terminal, cx| terminal.plus(cx)));
        let work = self.repo.as_ref().zip(self.server).and_then(|(repo, server)| server::work(repo, server, cx));
        let language = self.language.map(|language| {
            let line = div().flex_none().type_small().text_color(c.text_faint).px(px(6.));
            line.when_else(work.is_some(), |el| el.children(work), |el| el.child(language))
        });
        let close = self.open.is_some().then(|| {
            let close = cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx));
            Button::icon("close-drawer", Icon::ChevronDown, "Fermer").small().on_click(close)
        });
        div()
            .row()
            .flex_none()
            .h(px(BAR))
            .px(px(8.))
            .gap(px(2.))
            .border_t_1()
            .border_color(c.line)
            .children(tabs)
            .child(div().fill())
            .children(language)
            .children(plus)
            .children(close)
            .into_any_element()
    }

    fn place(&self, index: usize, place: &Spot, text: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let at = self.cursor == Some(index);
        let name = words::file_name(&place.path).to_string();
        div()
            .id(("place", index))
            .test_support()
            .role(accesskit::Role::ListItem)
            .aria_label(format!("{}, ligne {}", place.path, place.line))
            .tooltip(tip(format!("{}:{}", place.path, place.line)))
            .row()
            .w_full()
            .h(px(ROW))
            .gap(px(12.))
            .px(px(8.))
            .rounded(px(size::RADIUS))
            .cursor_pointer()
            .type_small()
            .when_else(at, |el| el.bg(c.hover), |el| el.hover(move |s| s.bg(c.hover)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.open_place(index, cx)))
            .child(
                div()
                    .row()
                    .flex_none()
                    .w(px(190.))
                    .child(div().truncate().child(name))
                    .child(div().flex_none().text_color(c.text_faint).child(format!(", ligne {}", place.line))),
            )
            .child(text)
            .into_any_element()
    }

    fn problem(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let c = *cx.colors();
        let problem = self.problems.get(index)?;
        let dot = match problem.level {
            Level::Error => Dot::new(Tone::Bad),
            Level::Warning => Dot::new(Tone::Bad).hollow(),
            Level::Info | Level::Hint => Dot::new(Tone::Faint),
        };
        let text = div()
            .row()
            .fill()
            .gap(px(8.))
            .child(dot)
            .child(div().min_w_0().truncate().child(problem.text.clone()))
            .child(div().flex_none().text_color(c.text_faint).child(problem.source.clone()))
            .into_any_element();
        Some(self.place(index, &problem.place, text, cx))
    }

    fn reference(&self, index: usize, cx: &mut Context<Self>) -> Option<AnyElement> {
        let place = self.found.as_ref()?.places.get(index)?;
        let text =
            div().fill().truncate().type_code().text_color(cx.colors().text_soft).child(place.text.trim().to_string());
        Some(self.place(index, place, text.into_any_element(), cx))
    }

    fn body(&self, tab: Tab, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let quiet =
            |text: String| div().px(px(16.)).py(px(10.)).text_color(c.text_faint).child(text).into_any_element();
        let count = self.places();
        let rows = |cx: &mut Context<Self>| {
            let rows = cx.processor(move |this: &mut Self, range: Range<usize>, _, cx| {
                let this = &*this;
                let row =
                    |index| if tab == Tab::Problems { this.problem(index, cx) } else { this.reference(index, cx) };
                range.filter_map(row).collect::<Vec<_>>()
            });
            uniform_list("places", count, rows).track_scroll(&self.scroll).flex_1().min_h_0().px(px(8.))
        };
        match tab {
            Tab::Problems if count == 0 => quiet("Aucun problème dans les fichiers modifiés.".into()),
            Tab::Problems => div().col().size_full().pt(px(4.)).child(rows(cx)).into_any_element(),
            Tab::References => match &self.found {
                None => quiet("Place le curseur sur un nom puis appuie sur Maj F12.".into()),
                Some(found) if found.places.is_empty() => quiet(format!("Aucune référence à « {} »", found.word)),
                Some(found) => div()
                    .col()
                    .size_full()
                    .pt(px(2.))
                    .child(
                        section_title(found.word.clone(), words::count(found.files, "fichier"), cx)
                            .flex_none()
                            .h(px(ROW + 4.))
                            .px(px(16.)),
                    )
                    .child(rows(cx))
                    .into_any_element(),
            },
            Tab::Terminal => div().size_full().children(self.terminal.clone()).into_any_element(),
            Tab::Debug => self.debugger.clone().into_any_element(),
        }
    }

    fn resize(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((from, height)) = self.drag else { return };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        self.height = (height + (from - event.position.y).as_f32()).clamp(LEAST, MOST);
        cx.notify();
    }

    /// The pointer leaves the edge during a drag, so the whole window listens.
    fn grip(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let this = cx.weak_entity();
        let listen = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        let _ = this.update(cx, |this, cx| this.resize(event, cx));
                    }
                });
            },
        );
        div()
            .id("drawer-grip")
            .absolute()
            .top(px(-3.))
            .left_0()
            .right_0()
            .h(px(6.))
            .cursor_row_resize()
            .hover(move |s| s.bg(c.line_strong))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.drag = Some((event.position.y, this.height));
                    window.prevent_default();
                    cx.stop_propagation();
                }),
            )
            .when(self.drag.is_some(), |el| el.child(listen.absolute().size_0()))
            .into_any_element()
    }
}

impl Focusable for Drawer {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match (self.open, &self.terminal) {
            (Some(Tab::Terminal), Some(terminal)) => terminal.focus_handle(cx),
            (Some(Tab::Debug), _) => self.debugger.focus_handle(cx),
            _ => self.focus.clone(),
        }
    }
}

impl Render for Drawer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _span = tracing::debug_span!("render.drawer").entered();
        let c = *cx.colors();
        let bar = self.bar(cx);
        let body = self.open.map(|tab| {
            let body = self.body(tab, cx);
            div()
                .id("drawer-body")
                .track_focus(&self.focus)
                .tab_index(0)
                .on_key_down(cx.listener(Self::press))
                .flex_1()
                .min_h_0()
                .border_t_1()
                .border_color(c.line)
                .child(body)
        });
        let grip = self.open.is_some().then(|| self.grip(cx));
        div().relative().col().size_full().child(bar).children(body).children(grip)
    }
}
