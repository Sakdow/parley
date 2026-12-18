//! A program that stops on a line: where it is, what it holds, what it prints.

use super::{Scope, Wish};
use crate::{client::Ask as _, words};
use protocol::{Command, DebugAction, DebugState, DebugVariable, RepoId, TestCase};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
use ui::prelude::*;

const ROW: f32 = 22.;

/// The lines where a program stops. All the views of this process share them.
#[derive(Default)]
pub struct Breakpoints {
    lines: BTreeMap<(RepoId, String), BTreeSet<u32>>,
}

struct Handle(Entity<Breakpoints>);
impl Global for Handle {}

impl Breakpoints {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if !cx.has_global::<Handle>() {
            let breakpoints = cx.new(|_| Self::default());
            cx.set_global(Handle(breakpoints));
        }
        cx.global::<Handle>().0.clone()
    }

    fn of(&self, repo: &RepoId, path: &str) -> Option<&BTreeSet<u32>> {
        self.lines.get(&(repo.clone(), path.to_string()))
    }

    pub fn lines<'a>(repo: &RepoId, path: &str, cx: &'a App) -> Option<&'a BTreeSet<u32>> {
        cx.try_global::<Handle>()?.0.read(cx).of(repo, path)
    }

    pub fn toggle(&mut self, repo: &RepoId, path: &str, line: u32, cx: &mut Context<Self>) {
        let lines = self.lines.entry((repo.clone(), path.to_string())).or_default();
        if !lines.remove(&line) {
            lines.insert(line);
        }
        self.send(repo, path, cx);
        cx.notify();
    }

    /// The text changed: the lines after `from` move.
    pub fn shift(&mut self, repo: &RepoId, path: &str, from: u32, by: i64, cx: &mut Context<Self>) {
        let Some(lines) = self.lines.get_mut(&(repo.clone(), path.to_string())) else { return };
        let moved = |line: u32| if line > from { (i64::from(line) + by).max(i64::from(from)) as u32 } else { line };
        *lines = lines.iter().map(|line| moved(*line)).collect();
        cx.notify();
    }

    pub fn send(&self, repo: &RepoId, path: &str, cx: &mut App) {
        let Some(lines) = self.of(repo, path) else { return };
        let action = DebugAction::Breakpoints { path: path.into(), lines: lines.iter().copied().collect() };
        cx.command(Command::Debug { repo: repo.clone(), action });
    }
}

/// Starts a test, or a file if no test is given.
pub fn start(repo: &RepoId, test: Option<TestCase>, path: &str, cx: &mut App) {
    let breakpoints = Breakpoints::global(cx);
    let paths: Vec<String> =
        breakpoints.read(cx).lines.keys().filter(|(other, _)| other == repo).map(|(_, path)| path.clone()).collect();
    for path in paths {
        breakpoints.update(cx, |breakpoints, cx| breakpoints.send(repo, &path, cx));
    }
    let program = test.is_none().then(|| path.to_string());
    cx.command(Command::Debug { repo: repo.clone(), action: DebugAction::Start { test, program } });
}

/// The repository whose program runs or stopped.
pub fn active<'a>(scope: &Scope, cx: &'a App) -> Option<(RepoId, &'a DebugState)> {
    let states = &cx.live().debug;
    let mut known = scope.repos.iter().filter_map(|repo| Some((repo.clone(), states.get(repo)?)));
    known.find(|(_, state)| state.running || state.stopped.is_some())
}

/// The line where the program is, in one file.
pub fn stopped_at(repo: &RepoId, path: &str, cx: &App) -> Option<u32> {
    let state = cx.live().debug.get(repo)?;
    state.stopped.as_ref()?;
    let frame = state.frames.first()?;
    (frame.path.as_deref() == Some(path)).then_some(frame.line)
}

/// Sends a step. False if nothing runs.
pub fn act(scope: &Scope, action: DebugAction, cx: &mut App) -> bool {
    let Some((repo, _)) = active(scope, cx) else { return false };
    cx.command(Command::Debug { repo, action });
    true
}

pub struct Debugger {
    scope: Rc<Scope>,
    frame: usize,
    output: ScrollHandle,
    focus: FocusHandle,
}

impl EventEmitter<Wish> for Debugger {}

impl Debugger {
    pub fn new(scope: Rc<Scope>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self { scope, frame: 0, output: ScrollHandle::new(), focus: cx.focus_handle() })
    }

    fn state<'a>(&self, cx: &'a App) -> Option<(RepoId, &'a DebugState)> {
        active(&self.scope, cx).or_else(|| {
            let states = &cx.live().debug;
            self.scope.repos.iter().find_map(|repo| Some((repo.clone(), states.get(repo)?)))
        })
    }

    pub fn is_on(&self, cx: &App) -> bool {
        self.state(cx).is_some()
    }

    fn controls(&self, state: &DebugState, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let stopped = state.stopped.is_some();
        let (tone, text) = match (&state.stopped, state.running) {
            (Some(reason), _) => (Tone::Text, words_of(reason)),
            (None, true) => (Tone::Good, "Le programme tourne"),
            (None, false) => (Tone::Faint, "Le programme est terminé"),
        };
        let button = |id: &'static str, glyph, name: &'static str, key: &'static str, action: DebugAction, on: bool| {
            let act = cx.listener(move |this, _: &ClickEvent, _, cx| {
                act(&this.scope, action.clone(), cx);
            });
            Button::icon(id, glyph, name).key(key).small().disabled(!on).on_click(act)
        };
        let alive = stopped || state.running;
        let go = if stopped || !alive {
            button("debug-go", Icon::Play, "Continuer", "F5", DebugAction::Continue, stopped)
        } else {
            button("debug-go", Icon::Pause, "Mettre en pause", "F6", DebugAction::Pause, true)
        };
        div()
            .row()
            .flex_none()
            .h(px(34.))
            .gap(px(2.))
            .px(px(10.))
            .border_b_1()
            .border_color(c.line)
            .child(go)
            .child(button("debug-over", Icon::StepOver, "Ligne suivante", "F10", DebugAction::StepOver, stopped))
            .child(button("debug-in", Icon::StepIn, "Entrer dans la fonction", "F11", DebugAction::StepIn, stopped))
            .child(button(
                "debug-out",
                Icon::StepOut,
                "Sortir de la fonction",
                "Maj F11",
                DebugAction::StepOut,
                stopped,
            ))
            .child(button("debug-stop", Icon::Stop, "Arrêter", "Maj F5", DebugAction::Stop, alive))
            .child(div().w(px(6.)))
            .child(Dot::new(tone))
            .child(div().pl(px(6.)).type_small().text_color(c.text_soft).truncate().child(text))
            .into_any_element()
    }

    fn frames(&self, repo: &RepoId, state: &DebugState, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = *cx.colors();
        let rows = state.frames.iter().enumerate().map(|(index, frame)| {
            let on = index == self.frame.min(state.frames.len() - 1);
            let (repo, path, line) = (repo.clone(), frame.path.clone(), frame.line);
            let open = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.frame = index;
                if let Some(path) = path.clone() {
                    cx.emit(Wish::File { repo: repo.clone(), path, at: Some((line, 1)) });
                }
                cx.notify();
            });
            let place = frame.path.as_deref().map(|path| format!("{}:{}", words::file_name(path), frame.line));
            let name = words::join([frame.name.clone(), place.clone().unwrap_or_default()]);
            div()
                .id(("frame", index))
                .test_support()
                .role(accesskit::Role::Button)
                .aria_label(name)
                .tab_index(0)
                .row()
                .w_full()
                .h(px(ROW))
                .gap(px(8.))
                .px(px(8.))
                .rounded(px(size::RADIUS))
                .cursor_pointer()
                .type_small()
                .text_color(if on { c.text } else { c.text_soft })
                .when(on, |el| el.bg(c.active))
                .hover(move |s| s.bg(c.hover))
                .focus_visible(move |s| s.bg(c.hover))
                .on_click(open)
                .child(div().fill().truncate().child(frame.name.clone()))
                .children(place.map(|place| div().flex_none().text_color(c.text_faint).child(place)))
                .into_any_element()
        });
        rows.collect()
    }

    fn variable(&self, index: usize, variable: &DebugVariable, cx: &mut Context<Self>) -> AnyElement {
        let c = *cx.colors();
        let depth = variable.name.matches('.').count();
        let name = variable.name.rsplit('.').next().unwrap_or(&variable.name).to_string();
        let children = variable.children;
        let open = cx.listener(move |this, _: &ClickEvent, _, cx| {
            act(&this.scope, DebugAction::Expand { variable: children }, cx);
        });
        let glyph = div()
            .size(px(12.))
            .flex_none()
            .when(children > 0, |el| el.child(icon(Icon::ChevronRight).size(px(12.)).text_color(c.text_faint)));
        div()
            .id(("variable", index))
            .test_support()
            .row()
            .w_full()
            .h(px(ROW))
            .gap(px(4.))
            .pl(px(4. + 12. * depth as f32))
            .pr(px(8.))
            .rounded(px(size::RADIUS))
            .type_code()
            .tooltip(tip(format!("{} : {}", variable.name, variable.kind)))
            .when(children > 0, |el| {
                el.role(accesskit::Role::Button)
                    .aria_label(format!("Ouvrir {name}"))
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.hover))
                    .focus_visible(move |s| s.bg(c.hover))
                    .on_click(open)
            })
            .child(glyph)
            .child(div().flex_none().text_color(c.text_soft).child(name))
            .child(div().fill().truncate().pl(px(8.)).text_color(c.text).child(variable.value.clone()))
            .into_any_element()
    }
}

fn words_of(reason: &str) -> &'static str {
    match reason {
        "breakpoint" => "Arrêté sur un point d’arrêt",
        "step" => "Arrêté après un pas",
        "exception" => "Arrêté sur une erreur",
        "pause" => "En pause",
        _ => "Arrêté",
    }
}

impl Focusable for Debugger {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Debugger {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = *cx.colors();
        let Some((repo, state)) = self.state(cx).map(|(repo, state)| (repo, state.clone())) else {
            return div().size_full();
        };
        let frames = self.frames(&repo, &state, cx);
        let variables: Vec<AnyElement> =
            state.variables.iter().enumerate().map(|(index, variable)| self.variable(index, variable, cx)).collect();
        let column = |id: &'static str| div().id(id).col().h_full().p(px(4.)).overflow_y_scroll();
        let quiet = |text: &'static str| div().p(px(4.)).type_small().text_color(c.text_faint).child(text);
        div().track_focus(&self.focus).col().size_full().child(self.controls(&state, cx)).child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .child(
                    column("frames").flex_none().w(px(220.)).border_r_1().border_color(c.line).map(|el| {
                        if frames.is_empty() { el.child(quiet("Aucune fonction")) } else { el.children(frames) }
                    }),
                )
                .child(column("variables").fill().map(|el| {
                    if variables.is_empty() { el.child(quiet("Aucune variable")) } else { el.children(variables) }
                }))
                .child(
                    column("debug-output")
                        .track_scroll(&self.output)
                        .flex_none()
                        .w(relative(0.3))
                        .px(px(10.))
                        .border_l_1()
                        .border_color(c.line)
                        .type_code()
                        .text_color(c.text_soft)
                        .child(state.output.trim_end().to_string()),
                ),
        )
    }
}
