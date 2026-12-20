//! The memory of the window process. The engine keeps it with its own, so one place knows the whole app.

use crate::client::Ask as _;
use gpui_kit::{App, AsyncApp};
use protocol::ProcessMemory;
use std::time::Duration;
use trace::anomaly::{self, Watch, Watched, Watcher};

const MINUTE: Duration = Duration::from_secs(60);
/// The minutes between two writes of the timings of the window.
const TIMINGS_EVERY: u32 = 10;

/// Measures the window process each minute, writes it in the log and gives it to the engine. A memory that is not
/// normal becomes an error of the app. The first measure waits a minute, after the start of the windows. The timings
/// of the window go to the disk on the same clock.
pub fn follow(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut watcher = Watcher::default();
        let mut minute = 0_u32;
        loop {
            cx.background_executor().timer(MINUTE).await;
            minute = minute.wrapping_add(1);
            if minute.is_multiple_of(TIMINGS_EVERY) {
                let percent = cx.update(|cx| cx.replica().settings.slow.slower_percent);
                cx.background_executor().spawn(async move { trace::keep_timings(percent) }).await;
            }
            let memory = measure(cx).await;
            trace::memory::log(&memory);
            let settings = cx.update(|cx| cx.replica().settings.memory.clone());
            let watch = cx.background_executor().spawn(async move { Watch::new(settings.window, &settings) }).await;
            for anomaly in watcher.add(memory.bytes(), &watch) {
                anomaly::report(&anomaly, Watched::Window, &memory);
            }
        }
    })
    .detach();
}

/// Measures now and gives the measure to the engine. The files of the kernel take some milliseconds to read, so another
/// thread reads them.
pub async fn measure(cx: &mut AsyncApp) -> ProcessMemory {
    let memory = cx.background_executor().spawn(async { trace::memory::usage() }).await;
    let sent = memory.clone();
    cx.update(|cx| cx.client().update(cx, |client, _| client.report_memory(sent)));
    memory
}
