//! The time from the launch of the app to its first images. Each start keeps it in the log and in the timings, and
//! `window --startup <runs>` prints it.

use crate::client::Ask as _;
use gpui_kit::{App, Window};
use std::{
    // rules: allow(frame) `--startup` launches the app before any window, outside the frames
    process::Command,
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// When the launcher started the program, in microseconds since 1970. Without it, the load of the program does not count.
const LAUNCHED: &str = "APP_LAUNCHED_AT";
/// With `--startup-once`, the file that receives the trace of the start, for <https://ui.perfetto.dev>.
const TRACE_FILE: &str = "APP_STARTUP_TRACE";
pub const ONCE: &str = "--startup-once";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The system loaded the program.
    Main,
    Traces,
    /// The display and the graphics card answer.
    Display,
    /// The fonts and the colors are ready.
    Design,
    /// The system gave the window and its surface on the graphics card.
    Surface,
    /// The views of the window exist.
    Views,
    /// The window is open and its first frame starts.
    Window,
    /// The first image is on the screen.
    Image,
    Connected,
    /// The state of the engine is here.
    State,
    /// The messages of the first thread are here.
    Page,
    /// The first page with its content is on the screen.
    Content,
}

struct Start {
    main: Instant,
    /// The time that the system took before `main`.
    load: Duration,
    steps: Mutex<Vec<(Step, Duration)>>,
}

static START: OnceLock<Start> = OnceLock::new();
static ONE_RUN: AtomicBool = AtomicBool::new(false);

/// The first line of `main`. With `one_run`, the app prints the steps and stops after the last one.
pub fn begin(one_run: bool) {
    let launched = std::env::var(LAUNCHED).ok().and_then(|at| at.parse().ok()).map(Duration::from_micros);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let load = launched.map(|launched| now.saturating_sub(launched)).unwrap_or_default();
    ONE_RUN.store(one_run, Ordering::Relaxed);
    let _ = START.set(Start { main: Instant::now(), load, steps: Mutex::default() });
    mark(Step::Main);
}

/// Keeps the time of a step the first time that it occurs.
pub fn mark(step: Step) {
    let Some(start) = START.get() else { return };
    let at = start.load + start.main.elapsed();
    let mut steps = start.steps.lock().unwrap_or_else(PoisonError::into_inner);
    if steps.iter().all(|(known, _)| *known != step) {
        steps.push((step, at));
    }
}

/// The first call is in the first frame, so the next frame finds it on the screen. This first image also tells a
/// version on trial that its window works.
pub fn drawn(window: &Window) {
    if START.get().is_none_or(|start| start.has(Step::Window)) {
        return;
    }
    mark(Step::Window);
    window.on_next_frame(|_, cx| {
        mark(Step::Image);
        cx.background_executor()
            .spawn(async {
                ::link::window_drew();
                ::link::tell_opener(&::link::state_folder());
            })
            .detach();
    });
}

/// The content of the first page is in the state, so the next frame draws it and the one after it finds it on the screen.
pub fn content(window: &Window) {
    if START.get().is_none_or(|start| start.has(Step::Content)) {
        return;
    }
    window.on_next_frame(|window, _| window.on_next_frame(|_, cx| finish(cx)));
}

impl Start {
    fn has(&self, step: Step) -> bool {
        self.steps.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(known, _)| *known == step)
    }
}

fn finish(cx: &mut App) {
    let Some(start) = START.get().filter(|start| !start.has(Step::Content)) else { return };
    mark(Step::Content);
    let steps = start.steps.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let at = |step: Step| steps.iter().find(|(known, _)| *known == step).map(|(_, at)| at.as_millis() as u64);
    trace::measure("startup", start.main, Instant::now());
    tracing::info!(image_ms = at(Step::Image), content_ms = at(Step::Content), "the first page is on the screen");
    let limit = u64::from(cx.replica().settings.slow.start_ms);
    // A debug build is slow everywhere, so its starts say nothing.
    if !cfg!(debug_assertions) && is_slow(at(Step::Image), limit) && !ONE_RUN.load(Ordering::Relaxed) {
        tracing::error!(code = "window.slow_start", image_ms = at(Step::Image), limit, "The first image came late");
    }
    if ONE_RUN.load(Ordering::Relaxed) {
        if let Some(file) = std::env::var_os(TRACE_FILE)
            && let Err(error) = trace::dump(std::path::Path::new(&file))
        {
            tracing::warn!(%error, "the trace of the start is not written");
        }
        for (step, at) in &steps {
            // rules: allow(print) the command that starts this run reads the steps
            println!("{step:?} {}", at.as_micros());
        }
        cx.quit();
    }
}

/// A limit of zero turns the check off.
fn is_slow(image_ms: Option<u64>, limit: u64) -> bool {
    limit > 0 && image_ms.is_some_and(|ms| ms > limit)
}

/// Starts the app many times and gives a table: the median of each step, then the best and the worst run.
pub fn measure(runs: usize) -> anyhow::Result<String> {
    let program = std::env::current_exe()?;
    let mut steps: Vec<(String, Vec<u64>)> = Vec::new();
    for _ in 0..runs {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros();
        let run = Command::new(&program).arg(ONCE).env(LAUNCHED, now.to_string()).output()?;
        anyhow::ensure!(run.status.success(), "a run failed: {}", String::from_utf8_lossy(&run.stderr));
        for line in String::from_utf8_lossy(&run.stdout).lines() {
            let Some((name, at)) = line.split_once(' ') else { continue };
            let at = at.parse()?;
            match steps.iter_mut().find(|(known, _)| known == name) {
                Some((_, all)) => all.push(at),
                None => steps.push((name.to_string(), vec![at])),
            }
        }
    }
    Ok(table(steps))
}

fn table(mut steps: Vec<(String, Vec<u64>)>) -> String {
    let ms = |micros: u64| format!("{:.1}", micros as f64 / 1000.);
    steps.iter_mut().for_each(|(_, all)| all.sort_unstable());
    steps.sort_by_key(|(_, all)| all[all.len() / 2]);
    let mut text = format!("{:<10} {:>9} {:>9} {:>9}\n", "step", "median", "best", "worst");
    for (name, all) in &steps {
        let (median, best, worst) = (ms(all[all.len() / 2]), ms(all[0]), ms(all[all.len() - 1]));
        text.push_str(&format!("{name:<10} {median:>6} ms {best:>6} ms {worst:>6} ms\n"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_the_steps_in_the_order_of_the_time() {
        let steps = vec![("Image".into(), vec![90_000, 80_000, 100_000]), ("Main".into(), vec![4_000, 5_000, 4_500])];
        let text = table(steps);
        let lines: Vec<Vec<&str>> = text.lines().map(|line| line.split_whitespace().collect()).collect();
        assert_eq!(lines[1], ["Main", "4.5", "ms", "4.0", "ms", "5.0", "ms"]);
        assert_eq!(lines[2], ["Image", "90.0", "ms", "80.0", "ms", "100.0", "ms"]);
    }

    #[test]
    fn a_start_is_slow_only_past_a_limit_that_is_not_zero() {
        assert!(is_slow(Some(1200), 1000));
        assert!(!is_slow(Some(800), 1000));
        assert!(!is_slow(Some(1200), 0), "zero turns the check off");
        assert!(!is_slow(None, 1000), "a start without an image is not measured");
    }
}
