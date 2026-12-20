//! The correction that Claude proposes, or what happens before there is one.

use super::{
    FaultsPage,
    detail::source,
    facts::{self, DiffFile, DiffLine, Watch},
    link,
};
use crate::{
    client::Ask as _,
    go::{Target, go},
    words,
};
use accesskit::Role;
use gpui_kit::{TestSupportExt as _, component::highlighter::HighlightTheme};
use protocol::{Cure, Fault, FaultState, RepoId};
use std::rc::Rc;
use ui::{
    code::{self, LineKind, Runs},
    prelude::*,
};

const LABEL: f32 = 104.;
/// A longer correction scrolls in its own box.
const LINES: usize = 24;

pub struct Drawn {
    pub line: DiffLine,
    pub runs: Option<Runs>,
}

/// The colors of each line of each file. The removed lines and the added lines are two texts, so one
/// does not break the colors of the other.
pub fn colors(files: &[DiffFile], theme: &HighlightTheme) -> Vec<Vec<Runs>> {
    let color = |file: &DiffFile| {
        let language = code::language_of(&file.path);
        let side = |skipped: LineKind| {
            let shown = |line: &DiffLine| if line.kind == skipped { String::new() } else { line.text.to_string() };
            let text = file.lines.iter().map(shown).collect::<Vec<_>>().join("\n");
            code::highlight(language, &text, theme)
        };
        let (old, new) = (side(LineKind::Added), side(LineKind::Removed));
        let pick = |(at, line): (usize, &DiffLine)| {
            let from = if line.kind == LineKind::Removed { &old } else { &new };
            from.get(at).cloned().unwrap_or_default()
        };
        file.lines.iter().enumerate().map(pick).collect()
    };
    files.iter().map(color).collect()
}

pub(super) fn fact(name: &'static str, value: impl IntoElement, cx: &App) -> Div {
    let name = div().w(px(LABEL)).flex_none().text_color(cx.colors().text_faint).child(name);
    div().flex().gap(px(12.)).child(name).child(div().fill().child(value))
}

impl FaultsPage {
    pub(super) fn correction(&self, fault: &Fault, cx: &mut Context<Self>) -> Div {
        let is_ready = fault.state == FaultState::Studied && fault.cure.is_some();
        let note = (!is_ready).then(|| self.note(fault, cx));
        let cure = fault.cure.as_ref().map(|cure| self.cure(cure, cx));
        let title = if fault.cure.is_some() { "Correction proposée" } else { "Étude de Claude" };
        div().col().child(page_section(title, cx)).child(div().col().gap(px(20.)).children(note).children(cure))
    }

    fn cure(&self, cure: &Cure, cx: &mut Context<Self>) -> Div {
        let c = *cx.colors();
        let (sure, why) = facts::sure(cure.sure);
        let sure = div().child(sure).child(div().type_small().text_color(c.text_faint).child(why));
        let test = cure.test.trim().to_string();
        let repo = self.repo(cx);
        let files = self.open.iter().flat_map(|open| open.files.iter().zip(&open.drawn)).enumerate();
        let files: Vec<_> = files.map(|(at, (file, lines))| diff(at, file, lines, repo.as_ref(), cx)).collect();
        div()
            .col()
            .gap(px(10.))
            .child(fact("Cause", markdown("cause", cure.cause.trim().to_string(), cx), cx))
            .child(fact("Changement", markdown("change", cure.change.trim().to_string(), cx), cx))
            .when(!test.is_empty(), |el| el.child(fact("Test ajouté", div().type_code().truncate().child(test), cx)))
            .child(fact("Confiance", sure, cx))
            .child(div().col().gap(px(12.)).mt(px(8.)).children(files))
    }

    /// Why there is no correction yet, and what the user can do.
    fn note(&self, fault: &Fault, cx: &mut Context<Self>) -> Div {
        let replica = cx.replica();
        let session = replica.settings.maintainer.as_ref().and_then(|maintainer| maintainer.thread.as_ref());
        let session = session.and_then(|thread| replica.threads.get(thread));
        let (title, detail) = match fault.state {
            FaultState::Ignored => {
                ("Tu ignores cette erreur.".into(), "L’app continue de la compter, sans l’étudier.".into())
            }
            FaultState::Fixed => (
                "Tu as marqué cette erreur comme corrigée.".into(),
                "Si une version plus récente de l’app a encore l’erreur, elle revient dans la liste.".into(),
            ),
            FaultState::Studying => {
                let doing = session.map_or_else(|| "lit le code".into(), |thread| words::doing(&thread.activity));
                (format!("Claude {doing}."), "Sa correction arrive ici. Le code de l’app ne change pas.".into())
            }
            FaultState::Fixing => {
                let thread = fault.thread.as_ref().and_then(|thread| replica.threads.get(thread));
                let name = |thread: &protocol::Thread| format!("Le fil « {} » la corrige.", thread.title);
                let again = "Si la prochaine version a encore l’erreur, elle revient dans la liste.";
                (thread.map_or_else(|| "Un fil la corrige.".into(), name), again.into())
            }
            FaultState::Studied => (
                "Claude n’a pas trouvé la cause.".into(),
                "Sa session montre ce qu’il a lu. Une nouvelle étude part des derniers faits.".into(),
            ),
            FaultState::New => ("Claude n’a pas encore étudié cette erreur.".into(), self.next_step()),
        };
        let shows_session = matches!(fault.state, FaultState::Studying | FaultState::Studied);
        let session = session.filter(|_| shows_session).map(|thread| {
            Button::new("session", "Ouvrir la session").small().on_click(go(Target::Thread(thread.id.clone())))
        });
        let start = (self.watch == Watch::Off && fault.state == FaultState::New)
            .then(|| Button::new("link", "Lier une session").primary().on_click(|_, _, cx| link::pick_source(cx)));
        let text = div().fill().child(div().child(title)).child(div().text_color(cx.colors().text_faint).child(detail));
        div().row().gap(px(16.)).child(text).children(session).children(start)
    }

    fn next_step(&self) -> String {
        match self.watch {
            Watch::Off => "Lie le dossier du code de l’app, puis il cherche la cause.".into(),
            Watch::Opening => "L’app ouvre le dossier du code. L’étude commence ensuite.".into(),
            Watch::Paused => "Les études automatiques sont en pause. Tu peux lancer celle-ci.".into(),
            Watch::Full(count) => {
                let studies = words::count(count as usize, "étude");
                format!("Il a fini ses {studies} de l’heure. Tu peux quand même lancer celle-ci.")
            }
            Watch::On => "Il commence par les plus graves. Tu peux lancer celle-ci tout de suite.".into(),
        }
    }
}

fn diff(at: usize, file: &DiffFile, lines: &Rc<[Drawn]>, repo: Option<&RepoId>, cx: &App) -> Div {
    let c = *cx.colors();
    let first = file.lines.iter().find(|line| line.kind != LineKind::Same).and_then(|line| line.new.or(line.old));
    let height = lines.len().min(LINES) as f32 * size::CODE_LINE;
    let rows = {
        let lines = lines.clone();
        uniform_list(("diff", at), lines.len(), move |range, _, cx| {
            let line = |index: usize| {
                let Drawn { line, runs } = &lines[index];
                let drawn = code::Line {
                    old: line.old,
                    new: line.new,
                    kind: line.kind,
                    text: line.text.clone(),
                    runs: runs.clone(),
                    both: true,
                    lit: false,
                };
                let edge = cx.colors().line_strong;
                code::line(index, drawn, cx).when(line.jumps, |el| el.border_t_1().border_color(edge))
            };
            range.map(line).collect::<Vec<_>>()
        })
    };
    let head = div()
        .id(("diff-file", at))
        .test_support()
        .row()
        .gap(px(8.))
        .h(px(34.))
        .px(px(12.))
        .border_b_1()
        .border_color(c.line)
        .child(icon(Icon::File).size(px(size::ICON_SMALL)).text_color(c.text_faint))
        .child(div().fill().truncate().type_code().child(file.path.clone()))
        .child(div().text_color(c.added).child(format!("+{}", file.added)))
        .child(div().text_color(c.removed).child(format!("−{}", file.removed)));
    let head = match repo {
        Some(repo) => head
            .role(Role::Link)
            .aria_label(format!("Ouvrir {} dans le panneau Code", file.path))
            .tab_index(0)
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .focus_visible(move |s| s.bg(c.hover))
            .on_click(source(repo, &file.path, first)),
        None => head,
    };
    let rows = rows.with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained);
    div().card(cx).child(head).child(rows.h(px(height)).w_full())
}
