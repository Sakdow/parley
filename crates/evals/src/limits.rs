use std::time::Duration;

/// The wait of the engine for a text without a thread, so an answer that is too slow in the app fails here too.
pub const ANSWER_WAIT: Duration = Duration::from_secs(120);
/// The runs of each case when `--samples` is absent.
pub const SAMPLES: usize = 3;
