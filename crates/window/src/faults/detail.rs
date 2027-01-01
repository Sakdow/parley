//! One error: what happened, why, the correction of Claude, and what the user can do.

use super::{
    FaultsPage,
    correction::Drawn,
    facts::{self, DiffFile, Frame, Kind, Watch},
    list::mark,
};
use crate::{
    client::Ask as _,
    go::{Target, go},
    words,
};
use gpui_kit::TestSupportExt as _;
use protocol::{Fault, FaultId, FaultState, RepoId, Thread};
use std::rc::Rc;
use ui::{code::Runs, prelude::*};

/// The calls of a stack before "Show all".
const FRAMES: usize = 8;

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

/// Opens a file of the source in the page Code.
pub fn source(repo: &RepoId, path: &str, line: Option<u32>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    go(Target::File { repo: repo.clone(), path: path.to_string(), line })
}

impl FaultsPage {
    pub(super) fn detail(&self, fault: &Fault, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.open.as_ref()?;
        let log = fault_part("Log", cx).child(fault_log(facts::log(&fault.last), cx));
        let parts = [
            Some(fault_creature(mark(fault), facts::headline(&fault.last.message).0.to_string())),
            Some(self.title(fault, cx)),
            Some(self.cause(fault, cx)),
            advice(fault, cx),
            fault.cure.as_ref().map(|cure| self.cure(cure, cx)),
            Some(log),
            Some(fault_actions(self.answers(fault, cx))),
            self.files(cx),
            self.stack(fault, cx),
            Some(details(fault, cx)),
        ];
        let parts = parts.into_iter().flatten().map(IntoElement::into_any_element).collect();
        Some(fault_open(&open.scroll, parts))
    }

    fn title(&self, fault: &Fault, cx: &App) -> Div {
        let last = &fault.last;
        let (title, rest) = facts::headline(&last.message);
        let place = page_link("place", facts::place(last), cx).test_support().type_code();
        let place = match self.repo(cx).filter(|_| last.line > 0) {
            Some(repo) => place
                .aria_label(format!("Open {} in Code", facts::place(last)))
                .on_click(source(&repo, &last.file, Some(last.line)))
                .into_any_element(),
            None => fault_note(facts::place(last), cx).id("place").test_support().type_code().into_any_element(),
        };
        let seen = facts::seen(fault, cx.now(), cx.zone());
        fault_title(title.to_string(), seen, &facts::state(fault), place, rest, cx)
    }

    /// Why the error comes, or what happens until somebody knows.
    fn cause(&self, fault: &Fault, cx: &App) -> Div {
        let part = fault_part("Cause", cx);
        let known = facts::cause(fault).map(|cause| markdown("cause", cause.to_string(), cx));
        let note = |text: String| Some(fault_note(text, cx));
        match fault.state {
            FaultState::Studying => {
                let doing = self.session(cx).map(|thread| format!("It is {}.", words::doing(&thread.activity)));
                part.child(fault_work("Claude looks for the cause.")).children(doing.and_then(note))
            }
            FaultState::Fixing => {
                let thread = fault.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread));
                let place = thread.map(|thread| format!("Claude fixes it in “{}”.", words::thread_title(thread)));
                part.children(known).child(fault_work(place.unwrap_or_else(|| "Claude fixes it.".into())))
            }
            FaultState::Fixed => {
                part.children(known).children(note("It opens again if a newer version shows it.".into()))
            }
            FaultState::Ignored => {
                part.children(known).children(note("The app counts it. Claude does not study it.".into()))
            }
            FaultState::Studied if known.is_none() => part.child("Claude did not find it."),
            FaultState::New if known.is_none() => part.child(self.next_step()),
            _ => part.children(known),
        }
    }

    fn next_step(&self) -> &'static str {
        match self.watch {
            Watch::Off => "Link a session so that Claude looks for it.",
            Watch::Opening => "Claude looks for it when the source folder is open.",
            Watch::Paused => "Not studied. The studies are paused, but you can start this one.",
            Watch::Full(_) => "Not studied. The limit of this hour is reached, but you can start this one.",
            Watch::On => "Not studied. The worst errors go first.",
        }
    }

    fn session<'a>(&self, cx: &'a App) -> Option<&'a Thread> {
        let replica = cx.replica();
        let maintainer = replica.settings.maintainer.as_ref()?;
        replica.threads.get(maintainer.thread.as_ref()?)
    }

    /// The buttons, by what the error waits for. The last ones are possible at each moment.
    fn answers(&self, fault: &Fault, cx: &mut Context<Self>) -> Vec<Button> {
        type Act = fn(&mut FaultsPage, &Fault, &mut Window, &mut Context<FaultsPage>);
        let button = |id: &'static str, label: &'static str, act: Act| {
            let fault = fault.clone();
            let click = cx.listener(move |this, _: &ClickEvent, window, cx| act(this, &fault, window, cx));
            Button::new(id, label).on_click(click)
        };
        let can_study = self.watch.can_study();
        let study = |label| {
            let label = if fault.state == FaultState::New { label } else { "Study again" };
            let tip = "Claude reads the code and changes nothing";
            can_study.then(|| button("study", label, |this, fault, _, cx| this.study(&fault.id, cx)).tip(tip))
        };
        let app =
            || button("is-app", "It is from the app", |this, fault, window, cx| this.sort(fault, true, window, cx));
        let outside =
            || button("is-outside", "Not from the app", |this, fault, window, cx| this.sort(fault, false, window, cx));
        let ignore = || button("ignore", "Ignore", |this, fault, window, cx| this.ignore(fault, true, window, cx));
        let mut buttons: Vec<Button> = match (fault.state, Kind::of(fault)) {
            (FaultState::Studying, _) => vec![ignore()],
            (FaultState::Fixing, _) => {
                let thread = fault.thread.clone().filter(|thread| cx.replica().threads.contains_key(thread));
                let open = |thread| Button::new("open-fix", "Open conversation").on_click(go(Target::Thread(thread)));
                thread.map(open).into_iter().collect()
            }
            (_, Kind::Cured) => {
                let fix = button("fix", "Accept the fix", |this, fault, window, cx| this.fix(&fault.id, window, cx));
                let tip = if can_study { "Claude makes the fix in a new conversation" } else { "Link a session first" };
                let refuse = button("refuse", "Refuse", |this, fault, window, cx| this.refuse(&fault.id, window, cx));
                vec![fix.primary().tip(tip).disabled(!can_study), refuse]
            }
            (_, Kind::App) => study("Fix it with Claude").into_iter().chain([outside(), ignore()]).collect(),
            (_, Kind::Unsorted) => study("Ask Claude").into_iter().chain([app(), outside(), ignore()]).collect(),
            (_, Kind::Outside) => vec![app(), ignore()],
            (_, Kind::Fixed) => {
                vec![button("fixed", "It came back", |this, fault, _, cx| this.mark_fixed(&fault.id, false, cx))]
            }
            (_, Kind::Ignored) => {
                vec![button("ignore", "Bring it back", |this, fault, window, cx| this.ignore(fault, false, window, cx))]
            }
        };
        let session = matches!(fault.state, FaultState::Studying | FaultState::Studied).then(|| self.session(cx));
        let session = session.flatten().filter(|_| fault.cure.is_none()).map(|thread| {
            Button::new("session", "Open conversation").quiet().on_click(go(Target::Thread(thread.id.clone())))
        });
        let is_open = fault.state.is_open();
        let fixed = is_open.then(|| {
            let mark = button("fixed", "Mark as fixed", |this, fault, _, cx| this.mark_fixed(&fault.id, true, cx));
            mark.quiet().tip("It opens again if a newer version shows it")
        });
        let (glyph, label) = if self.copied { (Icon::Check, "Copied") } else { (Icon::Copy, "Copy error") };
        let copied = fault.clone();
        let copy = cx.listener(move |this, _: &ClickEvent, _, cx| this.copy(&copied, cx));
        buttons.extend(session.into_iter().chain(fixed).chain([Button::icon("copy", glyph, label).on_click(copy)]));
        buttons
    }

    /// The calls before the error. Those of the app are in the front, and each one opens its line.
    fn stack(&self, fault: &Fault, cx: &mut Context<Self>) -> Option<Div> {
        let open = self.open.as_ref().filter(|open| !open.frames.is_empty())?;
        let repo = self.repo(cx);
        let count = if open.all_frames { open.frames.len() } else { FRAMES.min(open.frames.len()) };
        let call = |(at, frame): (usize, &Frame)| {
            let place = frame.place.as_ref();
            let show = repo.as_ref().zip(place.filter(|_| frame.own));
            let show = show.map(|(repo, (file, line))| source(repo, file, Some(*line)));
            let place = place.map(|(file, line)| format!("{file}:{line}").into());
            fault_call(at, frame.call.clone(), place, frame.own, show, cx)
        };
        let calls: Vec<_> = open.frames[..count].iter().enumerate().map(call).collect();
        let more = (count < open.frames.len()).then(|| {
            let all = cx.listener(|this, _: &ClickEvent, _, cx| {
                if let Some(open) = &mut this.open {
                    open.all_frames = true;
                }
                cx.notify();
            });
            let label = format!("Show all {}", words::count(open.frames.len(), "call"));
            fault_actions([Button::new("all-frames", label).small().on_click(all)]).pt(px(8.))
        });
        let title = if fault.last.crash { "Calls before the crash" } else { "Calls" };
        Some(fault_part(title, cx).children(calls).children(more))
    }
}

/// What the user can do about an error that is not in the code of the app.
fn advice(fault: &Fault, cx: &App) -> Option<Div> {
    let advice = fault.verdict.as_ref().map(|verdict| verdict.advice.trim()).filter(|advice| !advice.is_empty())?;
    Some(fault_part("What you can do", cx).child(markdown("advice", advice.to_string(), cx)))
}

fn details(fault: &Fault, cx: &App) -> Div {
    let last = &fault.last;
    let when = |at| facts::when(at, cx.zone());
    let (version, commit) = facts::build(&last.build);
    let version = words::join([version.into(), commit.unwrap_or_default().into()]);
    let first =
        (!fault.first_build.is_empty() && !fault.is_new()).then(|| facts::build(&fault.first_build).0.to_string());
    let thread = last.thread.as_ref().and_then(|thread| cx.replica().threads.get(thread)).map(|thread| {
        let link = page_link("fault-thread", words::thread_title(thread), cx).test_support();
        fault_fact("Conversation", link.on_click(go(Target::Thread(thread.id.clone()))), cx)
    });
    let fact = |name: &'static str, value: String| fault_fact(name, value, cx);
    fault_part("Details", cx)
        .child(fact("First seen", when(fault.first_at)))
        .child(fact("Last seen", when(last.at)))
        .child(fact("Part", facts::process(last.process).into()))
        .child(fact("Version", version))
        .children(first.map(|first| fact("First version", first)))
        .children(fault.studied_at.map(|at| fact("Studied", when(at))))
        .children(facts::origin(fault).map(|origin| fact("Origin", origin)))
        .children(thread)
}
