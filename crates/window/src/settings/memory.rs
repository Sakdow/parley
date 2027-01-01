//! What takes the memory of the app, program by program.

use super::{
    SettingsPage,
    row::{Group, Line, group},
};
use crate::{client::Ask as _, words};
use protocol::{Heavy, MemoryKind, MemoryLimit, MemoryReport, MemoryWatch, ProcessMemory, RepoId, replica::Replica};
use std::{cmp::Reverse, time::Duration};
use ui::prelude::*;

/// Two hours, one bar a minute.
const MINUTES: usize = 120;
/// A part of a process smaller than this is not worth a word.
const SMALL: u64 = 10 << 20;

struct Program {
    name: String,
    /// The kinds of memory of a process of the app.
    kinds: String,
    now: u64,
    peak: u64,
    limit: Option<u64>,
}

impl Program {
    fn detail(&self) -> String {
        let limit = self.limit.map(|limit| format!(", limit {}", words::bytes(limit))).unwrap_or_default();
        let peak = format!("Peak {}{limit}", words::bytes(self.peak));
        if self.kinds.is_empty() { peak } else { format!("{peak}. {}.", self.kinds) }
    }
}

fn kind_name(kind: MemoryKind) -> &'static str {
    match kind {
        MemoryKind::Data => "Data",
        MemoryKind::Graphics => "Graphics",
        MemoryKind::Code => "Code",
        MemoryKind::Files => "Files",
    }
}

fn kinds(memory: &ProcessMemory) -> String {
    let mut kinds: Vec<_> = memory.kinds.iter().filter(|(_, bytes)| *bytes >= SMALL).collect();
    kinds.sort_by_key(|(_, bytes)| Reverse(*bytes));
    let words: Vec<String> =
        kinds.iter().map(|(kind, bytes)| format!("{} {}", kind_name(*kind), words::bytes(*bytes))).collect();
    words.join(", ")
}

fn program_name(program: &Heavy, replica: &Replica) -> String {
    let repo = |repo: &RepoId| replica.repos.get(repo).map_or_else(|| repo.to_string(), |known| known.name.clone());
    match program {
        Heavy::Thread { thread } => match replica.threads.get(thread) {
            Some(thread) => format!("Claude · {}", thread.title),
            None => "Claude".into(),
        },
        Heavy::App => "Claude · app questions".into(),
        Heavy::Language { repo: at, language } => format!("{language} language server · {}", repo(at)),
        Heavy::Test { repo: at } => format!("Tests · {}", repo(at)),
        Heavy::Debug { repo: at } => format!("Debugger · {}", repo(at)),
    }
}

fn programs(report: &MemoryReport, replica: &Replica) -> Vec<Program> {
    let watch = &replica.settings.memory;
    let process = |name: &str, memory: &ProcessMemory, limit: MemoryLimit| Program {
        name: name.into(),
        kinds: kinds(memory),
        now: memory.bytes(),
        peak: memory.peak_bytes,
        limit: limit.bytes(report.computer_bytes),
    };
    let mut lines: Vec<Program> = report.window.iter().map(|window| process("Windows", window, watch.window)).collect();
    lines.push(process("Engine", &report.engine, watch.engine));
    let mut programs: Vec<Program> = report
        .programs
        .iter()
        .map(|program| Program {
            name: program_name(&program.program, replica),
            kinds: String::new(),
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
        "A program over its limit stops. The windows and the engine report an app error over theirs".to_string();
    if let Some(rise) = watch.rise.bytes(report.computer_bytes) {
        let time = words::duration(Duration::from_secs(u64::from(watch.rise_mins) * 60));
        text.push_str(&format!(", or after a steady rise of {} in {time}", words::bytes(rise)));
    }
    text.push('.');
    text
}

impl SettingsPage {
    pub(super) fn memory(&self, cx: &App) -> Group {
        let name = "Memory of the last two hours";
        let Some(report) = &self.memory else { return group(name, [Line::new("Looks at the memory", "")]) };
        let programs = programs(report, cx.replica());
        let total: u64 = programs.iter().map(|program| program.now).sum();
        let of = format!("Of the {} of this computer", words::bytes(report.computer_bytes));
        let mut all = Line::new("All the programs", of).control(setting_value(words::bytes(total), cx));
        if report.history.len() > 1 {
            all = all.child(memory_chart(minutes(report), cx));
        }
        let rows = programs.into_iter().enumerate().map(|(at, program)| {
            let detail = program.detail();
            let now = words::bytes(program.now);
            let of = |bytes: u64, limit: u64| (bytes as f64 / limit as f64 * 100.) as f32;
            let value = match program.limit.filter(|limit| *limit > 0) {
                Some(limit) => setting_meter(of(program.now, limit), of(program.peak, limit), now, cx),
                None => setting_value(now, cx),
            };
            Line::new(program.name, detail).id(("memory-line", at)).control(value)
        });
        let limits = Line::new("Limits", limits(report, &cx.replica().settings.memory));
        group(name, std::iter::once(all).chain(rows).chain([limits]))
    }
}

/// The whole app over the last two hours. A minute without a point, such as a minute without the engine, is empty.
fn minutes(report: &MemoryReport) -> Vec<Option<u64>> {
    let now = report.history.last().map_or(0, |point| point.minute);
    let mut minutes = vec![None; MINUTES];
    for point in &report.history {
        let ago = usize::try_from(now - point.minute).unwrap_or(MINUTES);
        if let Some(slot) = MINUTES.checked_sub(ago + 1) {
            minutes[slot] = Some(point.window + point.engine + point.programs);
        }
    }
    minutes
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
        let names: Vec<String> = programs(&report, &Replica::default()).into_iter().map(|line| line.name).collect();
        assert_eq!(names, ["Windows", "Engine", "Claude", "Claude · app questions"]);
    }

    #[test]
    fn a_process_says_its_largest_kinds() {
        let memory = ProcessMemory {
            kinds: vec![(MemoryKind::Code, 60 << 20), (MemoryKind::Data, 420 << 20), (MemoryKind::Files, 6 << 20)],
            peak_bytes: 0,
        };
        assert_eq!(kinds(&memory), "Data 420 MB, Code 60 MB", "a small part is not worth a word");
    }

    #[test]
    fn the_note_says_what_each_limit_does() {
        let report = MemoryReport { computer_bytes: 32 << 30, ..MemoryReport::default() };
        let text = limits(&report, &MemoryWatch::default());
        assert!(text.ends_with("over theirs, or after a steady rise of 256 MB in 1h."), "{text}");
        let quiet = MemoryWatch { rise: MemoryLimit::None, ..MemoryWatch::default() };
        assert!(limits(&report, &quiet).ends_with("over theirs."));
    }
}
