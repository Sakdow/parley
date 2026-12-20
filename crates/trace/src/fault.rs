use crate::{Trace, log::Fields, scrub};
use protocol::{FaultReport, Timestamp};
use std::{
    backtrace::Backtrace,
    cell::Cell,
    fs,
    panic::{self, PanicHookInfo},
    path::{Path, PathBuf},
    sync::Arc,
};
use tracing::Metadata;

const CRASHES: &str = "crashes";
const CRASHES_KEPT: usize = 50;
const FRAMES: usize = 24;
const SOURCE: &str = "crates/";

pub fn from_event(
    trace: &Trace,
    meta: &Metadata,
    fields: &Fields,
    spans: Vec<String>,
    thread: Option<String>,
) -> FaultReport {
    let message = fields.get("message").unwrap_or_default();
    let message = match fields.get("error") {
        Some(error) => format!("{message}. {}", scrub(error)),
        None => scrub(message),
    };
    let code = fields.get("code").map_or_else(|| meta.target().replace("::", "."), str::to_string);
    // `part` is one case of the code, such as the kind of an effect. It is a name from the code, never a value.
    let code = match fields.get("part") {
        Some(part) => format!("{code}.{part}"),
        None => code,
    };
    FaultReport {
        code,
        message,
        crash: false,
        process: trace.process,
        file: relative(meta.file().unwrap_or_default()),
        line: meta.line().unwrap_or(0),
        build: trace.build.clone(),
        spans,
        trail: trace.trail(),
        backtrace: Vec::new(),
        thread: thread.map(Into::into),
        count: 1,
        at: Timestamp::now(),
    }
}

/// Writes a report for each panic. If the process stops, the next start sends it.
pub fn catch_panics(trace: Arc<Trace>) {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        thread_local!(static INSIDE: Cell<bool> = const { Cell::new(false) });
        if !INSIDE.replace(true) {
            let report = from_panic(&trace, info);
            let _ = save(&trace.folder, &report);
            trace.worker.fault(report);
            INSIDE.set(false);
        }
        before(info);
    }));
}

fn from_panic(trace: &Trace, info: &PanicHookInfo) -> FaultReport {
    let message = info
        .payload()
        .downcast_ref::<&str>()
        .map(|text| text.to_string())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic without a text".into());
    let frames = frames(&Backtrace::force_capture().to_string());
    let mut place = info.location().map(|l| (relative(l.file()), l.line())).unwrap_or_default();
    if !place.0.starts_with(SOURCE)
        && let Some(own) = frames.iter().find_map(|frame| own_place(frame))
    {
        place = own;
    }
    FaultReport {
        code: "panic".into(),
        message: scrub(&message),
        crash: true,
        process: trace.process,
        file: place.0,
        line: place.1,
        build: trace.build.clone(),
        spans: std::thread::current().name().map(|name| format!("thread {name}")).into_iter().collect(),
        trail: trace.trail(),
        backtrace: frames,
        thread: None,
        count: 1,
        at: Timestamp::now(),
    }
}

/// `function at file:line` for the frames of the app and of its libraries. The frames of the panic
/// itself and of the standard library say nothing.
fn frames(backtrace: &str) -> Vec<String> {
    let mut frames = Vec::new();
    let mut function = "";
    for line in backtrace.lines().map(str::trim) {
        match line.strip_prefix("at ") {
            Some(place) => {
                let noise =
                    place.contains("/rustc/") || place.contains("/library/") || function.contains("trace::fault::");
                if !noise {
                    let place = place.rsplit_once(':').map_or(place, |(place, _)| place);
                    frames.push(format!("{function} at {}", relative(place)));
                }
            }
            None => function = line.split_once(": ").map_or(line, |(_, name)| name),
        }
        if frames.len() == FRAMES {
            break;
        }
    }
    frames
}

fn own_place(frame: &str) -> Option<(String, u32)> {
    let (_, place) = frame.rsplit_once(" at ")?;
    let (file, line) = place.rsplit_once(':')?;
    file.starts_with(SOURCE).then(|| Some((file.to_string(), line.parse().ok()?)))?
}

/// The path in the source folder, or in the library for a dependency.
fn relative(path: &str) -> String {
    // The standard library writes `./` for the current folder.
    let rest = path.strip_prefix("./");
    if let Some(rest) = rest.filter(|rest| rest.starts_with("crates/")) {
        return rest.to_string();
    }
    let full = rest.and_then(|rest| Some(std::env::current_dir().ok()?.join(rest)));
    let full = full.map(|path| path.to_string_lossy().into_owned());
    let path = full.as_deref().unwrap_or(path);
    if let Some((_, rest)) = path.split_once("/registry/src/") {
        return rest.split_once('/').map_or(rest, |(_, rest)| rest).to_string();
    }
    match path.rfind("/crates/") {
        Some(at) => path[at + 1..].to_string(),
        None => path.to_string(),
    }
}

fn save(folder: &Path, report: &FaultReport) -> std::io::Result<()> {
    let folder = folder.join(CRASHES);
    fs::create_dir_all(&folder)?;
    let name = format!("{}-{}.json", report.at.0, std::process::id());
    fs::write(folder.join(name), serde_json::to_vec_pretty(report)?)
}

/// The crash reports that are on the disk, from the oldest.
pub fn crashes(folder: &Path) -> Vec<(PathBuf, FaultReport)> {
    let mut files: Vec<PathBuf> =
        fs::read_dir(folder.join(CRASHES)).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    let extra = files.len().saturating_sub(CRASHES_KEPT);
    files.drain(..extra).for_each(|file| drop(fs::remove_file(file)));
    files
        .into_iter()
        .filter_map(|file| {
            let report = serde_json::from_slice(&fs::read(&file).ok()?).ok()?;
            Some((file, report))
        })
        .collect()
}

/// The crashes of the runs before this one. Each comes one time.
pub fn take_crashes(folder: &Path) -> Vec<FaultReport> {
    crashes(folder)
        .into_iter()
        .filter(|(file, _)| file.extension().is_some_and(|extension| extension == "json"))
        .filter_map(|(file, report)| fs::rename(&file, file.with_extension("seen")).ok().map(|()| report))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_no_folder_of_the_computer() {
        assert_eq!(relative("/home/me/dev/app/crates/store/src/lib.rs"), "crates/store/src/lib.rs");
        assert_eq!(relative("crates/store/src/lib.rs"), "crates/store/src/lib.rs");
        assert_eq!(relative("/home/me/.cargo/registry/src/index-1/gpui-0.3.0/src/app.rs"), "gpui-0.3.0/src/app.rs");
    }

    #[test]
    fn a_backtrace_keeps_only_the_useful_frames() {
        let text = "   0: std::panicking::begin\n             at /rustc/abc/library/std/src/panicking.rs:1:5\n   1: store::commit\n             at ./crates/store/src/lib.rs:40:9\n";
        assert_eq!(frames(text), ["store::commit at crates/store/src/lib.rs:40"]);
        assert_eq!(own_place(&frames(text)[0]), Some(("crates/store/src/lib.rs".into(), 40)));
    }
}
