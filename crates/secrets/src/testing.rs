use rustix::time::{ClockId, clock_gettime};
use std::time::Duration;

/// The processor time of `work` on this thread. The other programs of the computer do not change it much.
pub(crate) fn cpu_time<T>(work: impl FnOnce() -> T) -> (T, Duration) {
    let now = || {
        let time = clock_gettime(ClockId::ThreadCPUTime);
        Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
    };
    let start = now();
    let out = work();
    (out, now() - start)
}
