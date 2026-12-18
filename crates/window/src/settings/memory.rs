//! What takes the memory of the app, program by program.

use super::SettingsPage;
use crate::{client::Ask as _, words};
use gpui_kit::TestSupportExt as _;
use protocol::{Heavy, MemoryKind, MemoryLimit, MemoryReport, MemoryWatch, ProcessMemory, RepoId, replica::Replica};
use std::{cmp::Reverse, time::Duration};
use ui::prelude::*;

/// Two hours, one bar a minute.
const MINUTES: usize = 120;
const GAP: f32 = 2.;
const CHART: f32 = 44.;
/// A part of a process smaller than this is not worth a word.
const SMALL: u64 = 10 << 20;

struct Line {
    name: String,
    /// The kinds of memory of a process of the app.
    detail: Option<String>,
    now: u64,
    peak: u64,
    limit: Option<u64>,
}

fn kind_name(kind: MemoryKind) -> &'static str {
    match kind {
        MemoryKind::Data => "Données",
        MemoryKind::Graphics => "Affichage",
        MemoryKind::Code => "Code",
        MemoryKind::Files => "Fichiers",
    }
}

fn kinds(memory: &ProcessMemory) -> String {
    let mut kinds: Vec<_> = memory.kinds.iter().filter(|(_, bytes)| *bytes >= SMALL).collect();
    kinds.sort_by_key(|(_, bytes)| Reverse(*bytes));
    let words: Vec<String> =
        kinds.iter().map(|(kind, bytes)| format!("{} {}", kind_name(*kind), words::bytes(*bytes))).collect();
    words.join(" · ")
}

fn program_name(program: &Heavy, replica: &Replica) -> String {
    let repo = |repo: &RepoId| replica.repos.get(repo).map_or_else(|| repo.to_string(), |known| known.name.clone());
    match program {
        Heavy::Thread { thread } => match replica.threads.get(thread) {
            Some(thread) => format!("Claude · {}", thread.title),
            None => "Claude".into(),
        },
        Heavy::App => "Claude · questions de l’app".into(),
        Heavy::Language { repo: at, language } => format!("Serveur de langage {language} · {}", repo(at)),
        Heavy::Terminal { .. } => "Terminal".into(),
        Heavy::Test { repo: at } => format!("Tests · {}", repo(at)),
        Heavy::Debug { repo: at } => format!("Débogueur · {}", repo(at)),
    }
}

fn lines(report: &MemoryReport, replica: &Replica) -> Vec<Line> {
    let watch = &replica.settings.memory;
    let process = |name: &str, memory: &ProcessMemory, limit: MemoryLimit| Line {
        name: name.into(),
        detail: Some(kinds(memory)).filter(|detail| !detail.is_empty()),
        now: memory.bytes(),
        peak: memory.peak_bytes,
        limit: limit.bytes(report.computer_bytes),
    };
    let mut lines: Vec<Line> = report.window.iter().map(|window| process("Fenêtres", window, watch.window)).collect();
    lines.push(process("Moteur", &report.engine, watch.engine));
    let mut programs: Vec<Line> = report
        .programs
        .iter()
        .map(|program| Line {
            name: program_name(&program.program, replica),
            detail: None,
            now: program.bytes,
            peak: program.peak_bytes,
            limit: program.limit_bytes,
        })
        .collect();
    programs.sort_by_key(|line| Reverse(line.now));
    lines.extend(programs);
    lines
}

/// What each limit does. A program stops, and the app itself reports an error that the maintainer can study.
fn limits(report: &MemoryReport, watch: &MemoryWatch) -> String {
    let mut text =
        "Au-delà de sa limite, un programme s’arrête. Les fenêtres et le moteur signalent une erreur de l’app \
                    au-delà de leur limite"
            .to_string();
    if let Some(rise) = watch.rise.bytes(report.computer_bytes) {
        let time = words::duration(Duration::from_secs(u64::from(watch.rise_mins) * 60));
        text.push_str(&format!(", ou après une hausse continue de {} en {time}", words::bytes(rise)));
    }
    text.push('.');
    text
}

impl SettingsPage {
    pub(super) fn memory(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let c = *cx.colors();
        let Some(report) = &self.memory else {
            let wait = div().py(px(7.)).text_color(c.text_faint).child("L’app mesure sa mémoire…");
            return vec![wait.into_any_element()];
        };
        let lines = lines(report, cx.replica());
        let total: u64 = lines.iter().map(|line| line.now).sum();
        let sum = div().row().items_baseline().gap(px(8.)).child(div().type_title().child(words::bytes(total))).child(
            div()
                .text_color(c.text_faint)
                .child(format!("sur {} de l’ordinateur", words::bytes(report.computer_bytes))),
        );
        let mut rows = vec![sum.into_any_element()];
        if report.history.len() > 1 {
            rows.push(self.chart(report, cx).into_any_element());
        }
        rows.push(self.table(&lines, cx).into_any_element());
        let note = |text: String| div().type_small().text_color(c.text_faint).child(text).into_any_element();
        let notes =
            div().col().gap(px(4.)).pt(px(7.)).child(note(limits(report, &cx.replica().settings.memory))).child(note(
                "« Données » compte aussi ce que l’app a libéré sans le rendre au système. Chaque minute, l’app écrit \
                 ces chiffres dans ses journaux."
                    .into(),
            ));
        rows.push(notes.into_any_element());
        rows
    }

    /// The whole app over the last two hours. A minute without a point, such as a minute without the engine, is empty.
    fn chart(&self, report: &MemoryReport, cx: &App) -> impl IntoElement + use<> {
        let c = *cx.colors();
        let now = report.history.last().map_or(0, |point| point.minute);
        let mut minutes = [None; MINUTES];
        for point in &report.history {
            let ago = usize::try_from(now - point.minute).unwrap_or(MINUTES);
            if let Some(slot) = MINUTES.checked_sub(ago + 1) {
                minutes[slot] = Some(point.window + point.engine + point.programs);
            }
        }
        let most = minutes.iter().flatten().copied().max().unwrap_or(1).max(1);
        let bars = minutes.into_iter().enumerate().map(|(at, total)| {
            let height = total.map_or(0., |total| (total as f32 / most as f32 * CHART).max(1.));
            let color = if at + 1 == MINUTES { c.text_soft } else { c.line_strong };
            div().flex_1().min_w(px(1.)).h(px(height)).bg(color)
        });
        let edge =
            div().row().justify_between().type_small().text_color(c.text_faint).child("il y a 2 h").child("maintenant");
        div()
            .id("memory-chart")
            .test_support()
            .aria_label("Mémoire de l’app sur les deux dernières heures")
            .col()
            .gap(px(4.))
            .pt(px(12.))
            .pb(px(7.))
            .child(div().row().items_end().gap(px(GAP)).h(px(CHART)).children(bars))
            .child(edge)
    }

    fn table(&self, lines: &[Line], cx: &App) -> Div {
        let c = *cx.colors();
        let cell = |text: String| div().w(px(96.)).flex_none().text_right().child(text);
        let head = div()
            .row()
            .h(px(size::NAV_ROW))
            .type_small()
            .text_color(c.text_faint)
            .child(div().fill().child("Programme"))
            .child(cell("Maintenant".into()))
            .child(cell("Au plus haut".into()))
            .child(cell("Limite".into()));
        let rows = lines.iter().enumerate().map(|(at, line)| {
            let limit = line.limit.map_or_else(|| "–".into(), words::bytes);
            let name =
                div().col().fill().min_w_0().child(div().truncate().child(line.name.clone())).children(
                    line.detail.clone().map(|detail| div().type_small().text_color(c.text_faint).child(detail)),
                );
            div()
                .id(("memory-line", at))
                .test_support()
                .aria_label(line.name.clone())
                .row()
                .items_start()
                .py(px(6.))
                .border_t_1()
                .border_color(c.line)
                .child(name)
                .child(cell(words::bytes(line.now)))
                .child(cell(words::bytes(line.peak)).text_color(c.text_faint))
                .child(cell(limit).text_color(c.text_faint))
        });
        div().col().pt(px(7.)).child(head).children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{MemoryPoint, ProgramMemory, ThreadId};

    #[test]
    fn the_largest_program_comes_first_after_the_app() {
        let thread = ThreadId::from("th_1");
        let program = |program, bytes| ProgramMemory { program, bytes, peak_bytes: bytes, limit_bytes: None };
        let report = MemoryReport {
            computer_bytes: 32_000_000_000,
            window: Some(ProcessMemory { kinds: vec![(MemoryKind::Data, 400_000_000)], peak_bytes: 500_000_000 }),
            engine: ProcessMemory { kinds: vec![(MemoryKind::Code, 30_000_000)], peak_bytes: 40_000_000 },
            programs: vec![program(Heavy::App, 200_000_000), program(Heavy::Thread { thread }, 900_000_000)],
            history: vec![MemoryPoint { minute: 1, window: 1, engine: 1, programs: 1 }],
        };
        let names: Vec<String> = lines(&report, &Replica::default()).into_iter().map(|line| line.name).collect();
        assert_eq!(names, ["Fenêtres", "Moteur", "Claude", "Claude · questions de l’app"]);
    }

    #[test]
    fn a_process_says_its_largest_kinds() {
        let memory = ProcessMemory {
            kinds: vec![(MemoryKind::Code, 60 << 20), (MemoryKind::Data, 420 << 20), (MemoryKind::Files, 6 << 20)],
            peak_bytes: 0,
        };
        assert_eq!(kinds(&memory), "Données 420 Mo · Code 60 Mo", "a small part is not worth a word");
    }

    #[test]
    fn the_note_says_what_each_limit_does() {
        let report = MemoryReport { computer_bytes: 32 << 30, ..MemoryReport::default() };
        let text = limits(&report, &MemoryWatch::default());
        assert!(text.ends_with("au-delà de leur limite, ou après une hausse continue de 256 Mo en 1 h."), "{text}");
        let quiet = MemoryWatch { rise: MemoryLimit::None, ..MemoryWatch::default() };
        assert!(limits(&report, &quiet).ends_with("au-delà de leur limite."));
    }
}
