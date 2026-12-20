//! One error: what happened, where, and the correction that Claude proposes.

use super::{
    FaultsPage,
    correction::Drawn,
    facts::{self, DiffFile, Frame, Group},
    list::mark,
};
use crate::{
    client::Ask as _,
    go::{Target, go},
    words,
};
use accesskit::Role;
use gpui_kit::TestSupportExt as _;
use protocol::{Fault, FaultId, FaultState, Process, RepoId};
use std::rc::Rc;
use ui::{code::Runs, prelude::*};

/// The calls of a stack before « Afficher les autres ».
const FRAMES: usize = 8;
/// Under this width the facts go under the correction.
const NARROW: f32 = 980.;

/// What the page keeps about the open error.
pub struct Detail {
    pub id: FaultId,
    pub files: Vec<DiffFile>,
    pub drawn: Vec<Rc<[Drawn]>>,
    /// The theme of the colors.
    dark: Option<bool>,
    diff: String,
    frames: Vec<Frame>,
    all_frames: bool,
    scroll: ScrollHandle,
}

impl Detail {
    pub fn new(fault: &Fault) -> Self {
        let mut detail = Self {
            id: fault.id.clone(),
            files: Vec::new(),
            drawn: Vec::new(),
            dark: None,
            diff: String::new(),
            frames: Vec::new(),
            all_frames: false,
            scroll: ScrollHandle::new(),
        };
        detail.update(fault);
        detail
    }

    /// True if the correction is new, so it needs its colors.
    pub fn update(&mut self, fault: &Fault) -> bool {
        self.frames = fault.last.backtrace.iter().map(|text| facts::frame(text)).collect();
        let diff = fault.cure.as_ref().map_or("", |cure| &cure.diff);
        if self.diff == diff {
            return false;
        }
        self.diff = diff.to_string();
        self.files = facts::diff(diff, &fault.last.file);
        self.dark = None;
        self.draw(&[]);
        true
    }

    pub fn needs_colors(&self, dark: bool) -> bool {
        !self.files.is_empty() && self.dark != Some(dark)
    }

    pub fn set_colors(&mut self, colors: &[Vec<Runs>], dark: bool) {
        self.dark = Some(dark);
        self.draw(colors);
    }

    fn draw(&mut self, colors: &[Vec<Runs>]) {
        let drawn = |(at, file): (usize, &DiffFile)| {
            let runs = |index: usize| colors.get(at).and_then(|file| file.get(index)).cloned();
            let lines = file.lines.iter().enumerate();
            lines.map(|(index, line)| Drawn { line: line.clone(), runs: runs(index) }).collect()
        };
        self.drawn = self.files.iter().enumerate().map(drawn).collect();
    }

    pub fn scroll_by(&self, by: f32) {
        let offset = self.scroll.offset();
        let y = (offset.y - px(by)).clamp(-self.scroll.max_offset().y, px(0.));
        self.scroll.set_offset(point(offset.x, y));
    }
}

/// An error from outside the app needs no correction in its code, unless the study still proposes one.
fn needs_code(fault: &Fault) -> bool {
    Group::of(fault) != Group::Outside || fault.cure.is_some()
}

/// Opens a file of the source in the Code panel.
pub fn source(repo: &RepoId, path: &str, line: Option<u32>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    go(Target::File { repo: repo.clone(), path: path.to_string(), line })
}

impl FaultsPage {
    pub(super) fn detail(&mut self, fault: &Fault, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(open) = &self.open else { return div() };
        let scroll = open.scroll.clone();
        let wide = f32::from(window.viewport_size().width) - size::SIDEBAR >= NARROW;
        let main = div()
            .col()
            .gap(px(32.))
            .child(self.verdict(fault, cx))
            .children(needs_code(fault).then(|| self.correction(fault, cx)))
            .children(self.stack(fault, cx))
            .children(trail(fault, cx));
        let side = facts_of(fault, cx);
        let body = if wide {
            let side = side.w(px(size::PAGE_SIDE)).flex_none();
            div().flex().items_start().gap(px(48.)).child(main.fill()).child(side)
        } else {
            div().col().gap(px(32.)).child(main).child(side)
        };
        div().col().size_full().child(page_column().flex_none().pt(px(16.)).child(self.path(fault, cx))).child(
            div().flex_1().min_h_0().child(
                div().id("fault").test_support().size_full().overflow_y_scroll().track_scroll(&scroll).child(
                    page_column()
                        .pt(px(14.))
                        .pb(px(48.))
                        .child(self.title(fault, cx))
                        .child(div().mt(px(28.)).child(body)),
                ),
            ),
        )
    }

    /// The way back to the list, and the errors beside this one.
    fn path(&self, fault: &Fault, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let ids = self.ids();
        let at = ids.iter().position(|id| *id == fault.id);
        let back = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.select(None, cx);
            this.focus.focus(window, cx);
        });
        let beside = |by: isize, id: &'static str, glyph: Icon, label: &'static str, key: &'static str| {
            let next = self.beside(&fault.id, by);
            let button = Button::icon(id, glyph, label).small().key(key).disabled(next.is_none());
            button.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(next.clone(), cx)))
        };
        let before = beside(-1, "before", Icon::ChevronUp, "Erreur précédente", "Alt ↑");
        let after = beside(1, "after", Icon::ChevronDown, "Erreur suivante", "Alt ↓");
        let back = Button::new("back", "Erreurs de l’app").small().quiet().tip("Échap").on_click(back);
        let count = at.map(|at| format!("{} sur {}", at + 1, ids.len()));
        div()
            .row()
            .gap(px(2.))
            .h(px(size::BUTTON))
            .child(div().ml(px(-9.)).child(back))
            .child(icon(Icon::ChevronRight).size(px(12.)).text_color(c.text_faint))
            .child(div().fill().pl(px(7.)).truncate().type_code().child(fault.last.code.clone()))
            .children(count.map(|count| div().mr(px(6.)).type_small().text_color(c.text_faint).child(count)))
            .child(before)
            .child(after)
    }

    fn title(&self, fault: &Fault, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let last = &fault.last;
        let (title, rest) = facts::headline(&last.message);
        let place = match self.repo(cx).filter(|_| last.line > 0) {
            Some(repo) => page_link("place", facts::place(last), cx)
                .test_support()
                .aria_label(format!("Ouvrir {} dans le panneau Code", facts::place(last)))
                .type_code()
                .on_click(source(&repo, &last.file, Some(last.line)))
                .into_any_element(),
            None => div()
                .id("place")
                .test_support()
                .min_w_0()
                .truncate()
                .type_code()
                .text_color(c.text_soft)
                .child(facts::place(last))
                .into_any_element(),
        };
        let state = div()
            .id("state")
            .test_support()
            .role(Role::Status)
            .aria_label(facts::state(fault))
            .row()
            .flex_none()
            .gap(px(7.))
            .child(mark(fault))
            .child(facts::state(fault));
        let rest = (!rest.is_empty()).then(|| div().mt(px(4.)).text_color(c.text_soft).child(rest.to_string()));
        let title = div()
            .col()
            .child(div().type_page().child(title.to_string()))
            .children(rest)
            .child(page_marks().child(state).child(place));
        page_title(title, self.actions(fault, cx))
    }

    fn actions(&self, fault: &Fault, cx: &mut Context<Self>) -> impl Iterator<Item = Button> + use<> {
        let (ignored, fixed) = (fault.state == FaultState::Ignored, fault.state == FaultState::Fixed);
        let can_study = self.watch.can_study();
        let id = fault.id.clone();
        let main = match fault.state {
            FaultState::Fixing => {
                let thread = fault.thread.clone().filter(|thread| cx.replica().threads.contains_key(thread));
                thread.map(|thread| Button::new("open-fix", "Ouvrir le fil").on_click(go(Target::Thread(thread))))
            }
            _ if Group::of(fault) == Group::Cured => {
                let fix = cx.listener(move |this, _: &ClickEvent, window, cx| this.fix(&id, window, cx));
                Some(Button::new("fix", "Corriger dans un fil").primary().disabled(!can_study).on_click(fix))
            }
            FaultState::New | FaultState::Studied if can_study => {
                let study = cx.listener(move |this, _: &ClickEvent, _, cx| this.study(&id, cx));
                let label = if fault.state == FaultState::New { "Étudier" } else { "Étudier à nouveau" };
                let button = Button::new("study", label).on_click(study);
                Some(if needs_code(fault) { button.primary() } else { button })
            }
            _ => None,
        };
        let id = fault.id.clone();
        let ignore = cx.listener(move |this, _: &ClickEvent, _, cx| this.ignore(&id, !ignored, cx));
        let ignore = (!fixed)
            .then(|| Button::new("ignore", if ignored { "Ne plus ignorer" } else { "Ignorer" }).on_click(ignore));
        let id = fault.id.clone();
        let mark = cx.listener(move |this, _: &ClickEvent, _, cx| this.mark_fixed(&id, !fixed, cx));
        let mark = (!ignored).then(|| {
            let (label, tip) = if fixed {
                ("Rouvrir", "L’erreur revient dans « À corriger »")
            } else {
                ("Marquer comme corrigée", "Elle revient si une version plus récente a encore l’erreur")
            };
            Button::new("fixed", label).tip(tip).on_click(mark)
        });
        let copied = fault.clone();
        let copy = cx.listener(move |this, _: &ClickEvent, _, cx| this.copy(&copied, cx));
        let (glyph, label) =
            if self.copied { (Icon::Check, "Erreur copiée") } else { (Icon::Copy, "Copier l’erreur") };
        [Some(Button::icon("copy", glyph, label).on_click(copy)), ignore, mark, main].into_iter().flatten()
    }

    /// The calls before the error. Those of the app are in the front, and each one opens its line.
    fn stack(&self, fault: &Fault, cx: &mut Context<Self>) -> Option<Div> {
        let open = self.open.as_ref().filter(|open| !open.frames.is_empty())?;
        let repo = self.repo(cx);
        let count = if open.all_frames { open.frames.len() } else { FRAMES.min(open.frames.len()) };
        let rows = open.frames[..count].iter().enumerate().map(|(at, frame)| call(at, frame, repo.as_ref(), cx));
        let rows: Vec<_> = rows.collect();
        let more = (count < open.frames.len()).then(|| {
            let all = cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(open) = &mut this.open {
                    open.all_frames = true;
                }
                cx.notify();
            });
            let label = format!("Tout afficher, {}", words::count(open.frames.len(), "appel"));
            div().flex().ml(px(-9.)).child(Button::new("all-frames", label).small().quiet().on_click(all))
        });
        let title = if fault.last.crash { "Pile de l’arrêt" } else { "Pile" };
        Some(div().col().child(page_section(title, cx)).child(div().col().mt(px(-6.)).children(rows)).children(more))
    }
}

fn call(at: usize, frame: &Frame, repo: Option<&RepoId>, cx: &App) -> AnyElement {
    let c = *cx.colors();
    let place = frame.place.as_ref().map(|(file, line)| format!("{file}:{line}"));
    let end = place.clone().map(|place| {
        let color = if frame.own { c.text_soft } else { c.text_faint };
        div().max_w(relative(0.55)).truncate().text_color(color).child(place)
    });
    let row = div()
        .id(("frame", at))
        .test_support()
        .row()
        .gap(px(16.))
        .h(px(size::TREE_ROW))
        .px(px(7.))
        .mx(px(-8.))
        .rounded(px(size::RADIUS))
        .border_1()
        .border_color(c.line.opacity(0.))
        .type_code()
        .text_color(if frame.own { c.text } else { c.text_faint })
        .child(div().fill().truncate().child(frame.call.clone()))
        .children(end);
    match (repo, &frame.place) {
        (Some(repo), Some((file, line))) if frame.own => row
            .role(Role::Link)
            .aria_label(format!("Ouvrir {}", place.unwrap_or_default()))
            .tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.border_color(c.link))
            .on_click(source(repo, file, Some(*line)))
            .into_any_element(),
        _ => row.into_any_element(),
    }
}

fn facts_of(fault: &Fault, cx: &App) -> Div {
    let c = *cx.colors();
    let last = &fault.last;
    let (version, commit) = facts::build(&last.build);
    let when = |at| facts::when(at, cx.zone());
    let part = match last.process {
        Process::Bridge => "Lien",
        process => facts::process(process),
    };
    let thread = last.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread)).map(|thread| {
        let title = div()
            .id("fault-thread")
            .test_support()
            .role(Role::Link)
            .aria_label(format!("Ouvrir le fil {}", thread.title))
            .tab_index(0)
            .min_w_0()
            .truncate()
            .text_color(c.link)
            .cursor_pointer()
            .focus_visible(|s| s.underline())
            .hover(|s| s.underline())
            .child(thread.title.clone())
            .on_click(go(Target::Thread(thread.id.clone())));
        fact_line("Fil", title, cx)
    });
    let spans = (!last.spans.is_empty()).then(|| {
        let spans = last.spans.iter().enumerate().map(|(depth, span)| {
            div()
                .row()
                .pl(px(depth.min(6) as f32 * 12.))
                .type_code()
                .text_color(if depth + 1 == last.spans.len() { c.text } else { c.text_soft })
                .child(div().truncate().child(span.clone()))
        });
        fact_group("Opérations en cours", cx).gap(px(2.)).children(spans)
    });
    div()
        .col()
        .gap(px(6.))
        .child(page_section("Faits", cx).mb(px(6.)))
        .child(fact("Nombre", facts::times(fault.count), cx))
        .child(fact("Première fois", when(fault.first_at), cx))
        .child(fact("Dernière fois", when(last.at), cx))
        .child(fact("Partie", part, cx))
        .child(fact("Version", version.to_string(), cx))
        .children(commit.map(|commit| fact("Commit", commit.to_string(), cx)))
        .when(!fault.first_build.is_empty() && !fault.is_new(), |el| {
            el.child(fact("Première version", facts::build(&fault.first_build).0.to_string(), cx))
        })
        .children(fault.studied_at.map(|at| fact("Étude", when(at), cx)))
        .children(thread)
        .children(spans)
}

/// The last commands before the error, from the oldest. The last point is the error.
fn trail(fault: &Fault, cx: &App) -> Option<Div> {
    let c = *cx.colors();
    let trail = &fault.last.trail;
    if trail.is_empty() {
        return None;
    }
    let count = trail.len();
    let names = trail.iter().cloned().chain([fault.last.code.clone()]);
    let steps = names.enumerate().map(|(at, name)| {
        let is_error = at == count;
        let half = |shown: bool| div().w(px(1.)).flex_1().when(shown, |el| el.bg(c.line_strong));
        let point = div()
            .col()
            .items_center()
            .w(px(7.))
            .flex_none()
            .child(half(at > 0))
            .child(Dot::new(if is_error { Tone::Bad } else { Tone::Faint }))
            .child(half(!is_error));
        let name = div()
            .row()
            .fill()
            .type_code()
            .text_color(if is_error { c.text } else { c.text_soft })
            .child(div().truncate().child(name));
        div().flex().h(px(size::TREE_ROW)).gap(px(12.)).child(point).child(name)
    });
    Some(div().col().child(page_section("Juste avant", cx)).child(div().col().mt(px(-6.)).children(steps)))
}
