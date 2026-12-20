//! What the page says about an error: its group, its state, its place, its correction as lines, and the
//! text to copy.

use crate::words;
use jiff::tz::TimeZone;
use protocol::{Fault, FaultId, FaultReport, FaultState, Maintainer, Process, Sure, Timestamp};
use ui::{code::LineKind, prelude::SharedString};

const HOUR: i64 = 3_600_000;
/// The source folder of each part of the app.
const SOURCE: &str = "crates/";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Claude has a correction, and the user decides.
    Cured,
    /// The code of the app is wrong.
    App,
    /// No study and no user said where the error comes from.
    Unsorted,
    /// The cause is outside the app: a folder that moved, the network, a value of the user.
    Outside,
    Fixed,
    Ignored,
}

impl Group {
    const ORDER: [Self; 6] = [Self::Cured, Self::App, Self::Unsorted, Self::Outside, Self::Fixed, Self::Ignored];

    pub fn of(fault: &Fault) -> Self {
        match (fault.state, &fault.verdict) {
            (FaultState::Fixed, _) => Self::Fixed,
            (FaultState::Ignored, _) => Self::Ignored,
            (FaultState::Studied, _) if fault.cure.is_some() => Self::Cured,
            (_, Some(verdict)) if !verdict.app => Self::Outside,
            (_, Some(_)) => Self::App,
            // A stop of a process is always in the code of the app.
            (_, None) if fault.last.crash => Self::App,
            (_, None) => Self::Unsorted,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Cured => "Corrections à relire",
            Self::App => "Erreurs de l’app",
            Self::Outside => "Pas une erreur de l’app",
            Self::Unsorted => "Pas encore classées",
            Self::Fixed => "Corrigées",
            Self::Ignored => "Ignorées",
        }
    }

    /// These errors wait for nothing, so their group stays closed until the user opens it.
    pub fn folds(self) -> bool {
        matches!(self, Self::Fixed | Self::Ignored)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Group { group: Group, count: usize, is_first: bool },
    Fault { id: FaultId, is_last: bool },
}

/// The lines of the list, from the faults in their order of weight.
pub fn entries(faults: &[&Fault], unfolded: &[Group]) -> Vec<Entry> {
    let mut entries = Vec::new();
    for group in Group::ORDER {
        let ids: Vec<_> =
            faults.iter().filter(|fault| Group::of(fault) == group).map(|fault| fault.id.clone()).collect();
        if ids.is_empty() {
            continue;
        }
        let count = ids.len();
        entries.push(Entry::Group { group, count, is_first: entries.is_empty() });
        if !group.folds() || unfolded.contains(&group) {
            let line = |(index, id)| Entry::Fault { id, is_last: index + 1 == count };
            entries.extend(ids.into_iter().enumerate().map(line));
        }
    }
    entries
}

/// What Claude can do for the errors at this moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    Off,
    Paused,
    /// The engine did not open the repository of the source.
    Opening,
    /// The number of studies for one hour is reached.
    Full(u32),
    On,
}

impl Watch {
    pub fn new(maintainer: Option<&Maintainer>, faults: &[&Fault], now: Timestamp) -> Self {
        let Some(maintainer) = maintainer else { return Self::Off };
        if maintainer.repo.is_none() {
            return Self::Opening;
        }
        if !maintainer.on {
            return Self::Paused;
        }
        let is_recent = |fault: &&&Fault| fault.studied_at.is_some_and(|at| now.0 - at.0 < HOUR);
        let waits = faults.iter().any(|fault| fault.state == FaultState::New);
        if waits && faults.iter().filter(is_recent).count() >= maintainer.per_hour as usize {
            return Self::Full(maintainer.per_hour);
        }
        Self::On
    }

    pub fn can_study(self) -> bool {
        matches!(self, Self::Paused | Self::Full(_) | Self::On)
    }
}

pub fn state(fault: &Fault) -> SharedString {
    if Group::of(fault) == Group::Outside {
        return label(fault).unwrap_or("Hors de l’app").to_string().into();
    }
    let state = match (fault.state, fault.cure.as_ref().map(|cure| cure.sure)) {
        (FaultState::Fixed, _) => "Corrigée",
        (FaultState::Ignored, _) => "Ignorée",
        (FaultState::Studying, _) => "Claude l’étudie",
        (FaultState::Fixing, _) => "Correction en cours",
        (FaultState::Studied, None) => "Cause non trouvée",
        (FaultState::Studied, Some(Sure::Proven)) => "Correction sûre",
        (FaultState::Studied, Some(Sure::Likely)) => "Correction probable",
        (FaultState::Studied, Some(Sure::Guess)) => "Correction à vérifier",
        (FaultState::New, _) => "Pas encore étudiée",
    };
    state.into()
}

/// The kind of the error in two or three words, as the study names it.
pub fn label(fault: &Fault) -> Option<&str> {
    let verdict = fault.verdict.as_ref()?;
    if verdict.by_user {
        return Some("Classée par toi");
    }
    Some(verdict.label.trim()).filter(|label| !label.is_empty())
}

/// How sure Claude is, and what that means.
pub fn sure(sure: Sure) -> (&'static str, &'static str) {
    match sure {
        Sure::Proven => ("Sûre", "Claude a lu le code qui échoue. Rien d’autre ne peut causer cette erreur."),
        Sure::Likely => ("Probable", "Le code correspond à l’erreur. Une autre cause reste possible."),
        Sure::Guess => ("À vérifier", "Il manque une information. Relis le diff avant de corriger."),
    }
}

pub fn process(process: Process) -> &'static str {
    match process {
        Process::Window => "Fenêtre",
        Process::Engine => "Moteur",
        Process::Bridge => "Lien avec Claude",
    }
}

/// `0.1.0+3f9c2aa` is the version and its commit.
pub fn build(build: &str) -> (&str, Option<&str>) {
    match build.split_once('+') {
        Some((version, commit)) => (version, Some(commit)),
        None => (build, None),
    }
}

pub fn times(count: u64) -> String {
    format!("{} fois", words::thousands(count))
}

/// The sentence that names the error, then what the system said about it.
pub fn headline(message: &str) -> (&str, &str) {
    let end = message.find('\n').into_iter().chain(message.find(". ").map(|at| at + 1)).min();
    let (first, rest) = message.split_at(end.unwrap_or(message.len()));
    (first.trim().trim_end_matches('.'), rest.trim())
}

pub fn place(report: &FaultReport) -> String {
    format!("{}:{}", report.file, report.line)
}

/// One call of the stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub call: SharedString,
    /// The file and the line, if the trace gives them.
    pub place: Option<(String, u32)>,
    /// The call is in the source of the app, and not in a library.
    pub own: bool,
}

pub fn frame(text: &str) -> Frame {
    let parts = text.rsplit_once(" at ").and_then(|(call, place)| {
        let (file, line) = place.rsplit_once(':')?;
        Some((call, file.to_string(), line.parse().ok()?))
    });
    match parts {
        Some((call, file, line)) => {
            let own = file.starts_with(SOURCE);
            Frame { call: call.to_string().into(), place: Some((file, line)), own }
        }
        None => Frame { call: text.to_string().into(), place: None, own: false },
    }
}

/// A file of the correction, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffFile {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub kind: LineKind,
    pub text: SharedString,
    /// The first line of a hunk, except in the first one.
    pub jumps: bool,
}

/// The numbers of a hunk: `@@ -40,3 +40,4 @@`.
fn starts(line: &str) -> Option<(u32, u32)> {
    let mut parts = line.strip_prefix("@@ -")?.split(" +");
    let number = |part: &str| part.split([',', ' ']).next()?.parse().ok();
    Some((number(parts.next()?)?, number(parts.next()?)?))
}

/// Reads the unified diff of a correction. Claude writes it, so a line without a mark is a line that
/// did not change, and a file without a header keeps the place of the error.
pub fn diff(text: &str, default: &str) -> Vec<DiffFile> {
    let new_file = |path: &str| DiffFile { path: path.to_string(), added: 0, removed: 0, lines: Vec::new() };
    let mut files: Vec<DiffFile> = Vec::new();
    let (mut old, mut new, mut jumps, mut in_hunk) = (1, 1, false, false);
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with("--- ") && lines.peek().is_some_and(|next| next.starts_with("+++ ")) {
            let before = name(&line[4..]);
            let after = lines.next().map_or("", |next| name(&next[4..]));
            files.push(new_file(if after == "/dev/null" { before } else { after }));
            (in_hunk, jumps) = (false, false);
            continue;
        }
        if let Some((at_old, at_new)) = starts(line) {
            if files.is_empty() {
                files.push(new_file(default));
            }
            jumps = files.last().is_some_and(|file| !file.lines.is_empty());
            (old, new, in_hunk) = (at_old, at_new, true);
            continue;
        }
        let Some(file) = files.last_mut().filter(|_| in_hunk && !line.starts_with('\\')) else { continue };
        let (kind, text) = match line.split_at_checked(1) {
            Some(("+", text)) => (LineKind::Added, text),
            Some(("-", text)) => (LineKind::Removed, text),
            Some((" ", text)) => (LineKind::Same, text),
            _ => (LineKind::Same, line),
        };
        let shown = (kind != LineKind::Added, kind != LineKind::Removed);
        file.added += u32::from(kind == LineKind::Added);
        file.removed += u32::from(kind == LineKind::Removed);
        file.lines.push(DiffLine {
            old: shown.0.then_some(old),
            new: shown.1.then_some(new),
            kind,
            text: text.to_string().into(),
            jumps: std::mem::take(&mut jumps),
        });
        old += u32::from(shown.0);
        new += u32::from(shown.1);
    }
    files.retain(|file| !file.lines.is_empty());
    files
}

/// The path of a header, without the prefix of git and without a date.
fn name(header: &str) -> &str {
    let path = header.split('\t').next().unwrap_or(header).trim();
    path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")).unwrap_or(path)
}

/// The error as markdown, for a ticket or a message.
pub fn markdown(fault: &Fault, now: Timestamp, zone: &TimeZone) -> String {
    let last = &fault.last;
    let mut text = format!("# {}\n\n", last.message);
    let mut fact = |name: &str, value: String| text.push_str(&format!("- {name} : {value}\n"));
    fact("Code", format!("`{}`", last.code));
    fact("Place", format!("`{}`", place(last)));
    fact("Processus", process(last.process).into());
    fact("Version", last.build.clone());
    if !fault.first_build.is_empty() && !fault.is_new() {
        fact("Première version", fault.first_build.clone());
    }
    fact("Nombre", times(fault.count));
    fact("Première fois", when(fault.first_at, zone));
    fact("Dernière fois", format!("{} ({})", when(last.at, zone), words::ago(now, last.at, zone)));
    if !last.spans.is_empty() {
        fact("Opérations", format!("`{}`", last.spans.join(" › ")));
    }
    if !last.trail.is_empty() {
        fact("Avant l’erreur", format!("`{}`", last.trail.join(" › ")));
    }
    if !last.backtrace.is_empty() {
        text.push_str(&format!("\n## Pile\n\n```\n{}\n```\n", last.backtrace.join("\n")));
    }
    if let Some(cure) = &fault.cure {
        text.push_str(&format!("\n## Correction proposée\n\nConfiance : {}.\n\n", sure(cure.sure).0.to_lowercase()));
        text.push_str(&format!("**Cause.** {}\n\n**Changement.** {}\n", cure.cause.trim(), cure.change.trim()));
        if !cure.test.trim().is_empty() {
            text.push_str(&format!("\n**Test.** `{}`\n", cure.test.trim()));
        }
        text.push_str(&format!("\n```diff\n{}\n```\n", cure.diff.trim_end()));
    }
    text
}

/// 16 décembre à 13:17
pub fn when(at: Timestamp, zone: &TimeZone) -> String {
    format!("{} à {}", words::date(at, zone), words::time(at, zone))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Cure, FaultVerdict};

    fn fault(code: &str, state: FaultState, cure: bool) -> Fault {
        let last = FaultReport {
            code: code.into(),
            message: "The size is not known".into(),
            crash: false,
            process: Process::Engine,
            file: "crates/git/src/diff.rs".into(),
            line: 40,
            build: "0.1.0+3f9c2aa".into(),
            spans: vec!["lane".into()],
            trail: vec!["send".into()],
            backtrace: Vec::new(),
            thread: None,
            count: 1,
            at: Timestamp(0),
        };
        let cure = cure.then(|| Cure {
            cause: "No commit.".into(),
            change: "Use the empty tree.".into(),
            diff: DIFF.into(),
            test: "an_empty_repo".into(),
            sure: Sure::Likely,
        });
        let first_at = Timestamp(0);
        let first_build = last.build.clone();
        Fault {
            id: last.id(),
            count: 2,
            first_at,
            first_build,
            studied_at: None,
            thread: None,
            last,
            state,
            cure,
            verdict: None,
        }
    }

    const DIFF: &str = "--- a/src/diff.rs\n+++ b/src/diff.rs\n@@ -40,3 +40,3 @@ impl Repo {\n a\n-b\n+c\n@@ -90 +90,2 @@\n z\n+-- sql\n\\ No newline at end of file\n";

    #[test]
    fn the_corrections_come_first_and_the_closed_ones_stay_folded() {
        let (a, b, c, d) = (
            fault("a", FaultState::New, false),
            fault("b", FaultState::Studied, true),
            fault("c", FaultState::Ignored, true),
            fault("d", FaultState::Fixed, false),
        );
        let groups = |entries: &[Entry]| {
            let name = |entry: &Entry| match entry {
                Entry::Group { group, count, .. } => format!("{} {count}", group.name()),
                Entry::Fault { id, is_last } => format!("{id} {is_last}"),
            };
            entries.iter().map(name).collect::<Vec<_>>()
        };
        let folded = entries(&[&b, &a, &c, &d], &[]);
        assert_eq!(
            groups(&folded),
            [
                "Corrections à relire 1",
                "b@crates/git/src/diff.rs true",
                "Pas encore classées 1",
                "a@crates/git/src/diff.rs true",
                "Corrigées 1",
                "Ignorées 1"
            ]
        );
        let fixed = entries(&[&b, &a, &c, &d], &[Group::Fixed]);
        assert_eq!(groups(&fixed)[4..], ["Corrigées 1", "d@crates/git/src/diff.rs true", "Ignorées 1"]);
        assert_eq!(entries(&[&b, &a, &c, &d], &[Group::Fixed, Group::Ignored]).len(), 8);
        assert_eq!(entries(&[], &[]), []);
    }

    #[test]
    fn the_verdict_puts_an_error_in_the_app_or_outside() {
        let verdict = |app, by_user| {
            let label = "Dossier déplacé".into();
            Some(FaultVerdict { app, label, cause: "c".into(), advice: String::new(), by_user, at: Timestamp(0) })
        };
        let outside = Fault { verdict: verdict(false, false), ..fault("a", FaultState::Studied, false) };
        assert_eq!((Group::of(&outside), state(&outside).as_ref()), (Group::Outside, "Dossier déplacé"));
        let app = Fault { verdict: verdict(true, true), ..fault("b", FaultState::New, false) };
        assert_eq!((Group::of(&app), label(&app)), (Group::App, Some("Classée par toi")));
        let crash = fault("c", FaultState::New, false);
        let crash = Fault { last: FaultReport { crash: true, ..crash.last.clone() }, ..crash };
        assert_eq!(Group::of(&crash), Group::App);
        let cured = Fault { verdict: verdict(true, false), ..fault("d", FaultState::Studied, true) };
        assert_eq!(Group::of(&cured), Group::Cured);
    }

    #[test]
    fn the_diff_has_the_numbers_of_both_sides() {
        let files = diff(DIFF, "x.rs");
        let [file] = &files[..] else { panic!("{files:?}") };
        assert_eq!((file.path.as_str(), file.added, file.removed), ("src/diff.rs", 2, 1));
        let lines: Vec<_> =
            file.lines.iter().map(|line| (line.old, line.new, line.text.as_ref(), line.jumps)).collect();
        assert_eq!(
            lines,
            [
                (Some(40), Some(40), "a", false),
                (Some(41), None, "b", false),
                (None, Some(41), "c", false),
                (Some(90), Some(90), "z", true),
                (None, Some(91), "-- sql", false),
            ]
        );
    }

    #[test]
    fn a_diff_that_claude_wrote_badly_still_shows() {
        let files = diff("@@ -1 +1 @@\n-é\n+è\nno mark\n\n", "src/lib.rs");
        assert_eq!(files[0].path, "src/lib.rs");
        assert_eq!(files[0].lines.len(), 4);
        assert_eq!(files[0].lines[2].text.as_ref(), "no mark");
        assert_eq!(diff("no diff at all", "x"), []);
        let gone = diff("--- a/old.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n", "x");
        assert_eq!(gone[0].path, "old.rs");
    }

    #[test]
    fn a_frame_knows_if_it_is_in_the_app() {
        let own = frame("window::panel::row at crates/window/src/panel/mod.rs:12");
        assert_eq!((own.own, own.place), (true, Some(("crates/window/src/panel/mod.rs".into(), 12))));
        let library = frame("gpui::list::layout at gpui-0.3.0/src/list.rs:80");
        assert!(!library.own && library.place.is_some());
        assert_eq!(frame("main"), Frame { call: "main".into(), place: None, own: false });
    }

    #[test]
    fn the_watch_says_why_nothing_starts() {
        let maintainer = |on, repo: Option<&str>| Maintainer {
            on,
            workspace: "w".into(),
            source: "/src".into(),
            repo: repo.map(Into::into),
            thread: None,
            per_hour: 1,
        };
        let now = Timestamp(2 * HOUR);
        let waiting = fault("a", FaultState::New, false);
        let studied = Fault { studied_at: Some(Timestamp(now.0 - 1)), ..fault("b", FaultState::Studied, true) };
        let watch = |known: Option<&Maintainer>, faults: &[&Fault]| Watch::new(known, faults, now);
        assert_eq!(watch(None, &[]), Watch::Off);
        assert_eq!(watch(Some(&maintainer(true, None)), &[]), Watch::Opening);
        assert_eq!(watch(Some(&maintainer(false, Some("r"))), &[]), Watch::Paused);
        assert_eq!(watch(Some(&maintainer(true, Some("r"))), &[&waiting, &studied]), Watch::Full(1));
        assert_eq!(watch(Some(&maintainer(true, Some("r"))), &[&studied]), Watch::On);
    }

    #[test]
    fn the_copy_has_the_facts_and_the_correction() {
        let text = markdown(&fault("git.measure", FaultState::Studied, true), Timestamp(0), &TimeZone::UTC);
        for part in ["# The size is not known", "`git.measure`", "diff.rs:40`", "2 fois", "probable", "```diff\n--- a/"]
        {
            assert!(text.contains(part), "{part} is not in {text}");
        }
        assert!(!text.contains("## Pile"));
    }

    #[test]
    fn the_title_is_the_first_sentence() {
        assert_eq!(headline("The forge did not answer. timed out"), ("The forge did not answer", "timed out"));
        assert_eq!(headline("left: 4\nright: 5. Done"), ("left: 4", "right: 5. Done"));
        assert_eq!(headline("No commit."), ("No commit", ""));
        assert_eq!(headline("len is 3.14"), ("len is 3.14", ""));
    }

    #[test]
    fn a_build_without_a_commit_is_only_a_version() {
        assert_eq!(build("0.1.0+3f9c2aa"), ("0.1.0", Some("3f9c2aa")));
        assert_eq!(build("0.1.0"), ("0.1.0", None));
    }
}
