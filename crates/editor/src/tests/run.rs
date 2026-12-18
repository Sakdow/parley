use crate::{
    Toolbox,
    limits::TEST_OUTPUT_BYTES,
    process::{Group, append_plain, memory_stop, tail},
};
use protocol::{Heavy, RepoId, TestCase, TestState};
use std::{
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    sync::mpsc,
    task::JoinHandle,
};

/// A test that runs. A drop stops the test and all its processes.
pub struct Running {
    states: mpsc::UnboundedReceiver<TestState>,
    output: Arc<Mutex<String>>,
    work: JoinHandle<()>,
}

impl Running {
    /// `Running`, then `Passed` or `Failed`, then `None`. Only `None` after a cancel.
    pub async fn next(&mut self) -> Option<TestState> {
        self.states.recv().await
    }

    /// The end of what the test printed until now, without colors.
    pub fn output(&self) -> String {
        lock(&self.output).clone()
    }

    pub fn cancel(&self) {
        self.work.abort();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Runs the command of a case. Needs a Tokio runtime.
pub fn run(tools: &Toolbox, repo: &RepoId, case: &TestCase, limit: Duration) -> Running {
    let (sender, states) = mpsc::unbounded_channel();
    let output = Arc::new(Mutex::new(String::new()));
    let work = tokio::spawn(work(tools.clone(), repo.clone(), case.clone(), limit, output.clone(), sender));
    Running { states, output, work }
}

#[tracing::instrument(skip_all)]
async fn work(
    tools: Toolbox,
    repo: RepoId,
    case: TestCase,
    limit: Duration,
    output: Arc<Mutex<String>>,
    states: mpsc::UnboundedSender<TestState>,
) {
    let _ = states.send(TestState::Running);
    let start = Instant::now();
    let result = tokio::time::timeout(limit, execute(&tools, &repo, &case, &output)).await;
    let ms = start.elapsed().as_millis() as u64;
    let failed = |reason: String| {
        let before = lock(&output).trim_end().to_owned();
        let text = if before.is_empty() { reason } else { format!("{before}\n\n{reason}") };
        TestState::Failed { ms, output: text }
    };
    let _ = states.send(match result {
        Ok(Ok(true)) if ran_nothing(&lock(&output)) => {
            failed("No test ran. The test is skipped, or its name is made during the run.".into())
        }
        Ok(Ok(true)) => TestState::Passed { ms },
        Ok(Ok(false)) => TestState::Failed { ms, output: tail(lock(&output).trim_end(), TEST_OUTPUT_BYTES).to_owned() },
        Ok(Err(reason)) => failed(reason),
        Err(_) => failed(format!("The test did not finish in {} s and the app stopped it.", limit.as_secs_f32())),
    });
}

/// `true` if the program says that all went well.
async fn execute(tools: &Toolbox, repo: &RepoId, case: &TestCase, output: &Arc<Mutex<String>>) -> Result<bool, String> {
    let (program, arguments) = case.command.split_first().ok_or("The command of the test is empty.")?;
    let folder = Path::new(&case.cwd);
    // A program of the repository is relative to the folder of the test.
    let path = if program.contains('/') { Some(folder.join(program)) } else { tools.on_path(program) };
    let path = path.filter(|path| path.exists());
    let path = path.ok_or_else(|| format!("`{program}` is not installed. Install the packages of the repository."))?;
    let (mut command, memory) = tools.grouped(&path, folder, Heavy::Test { repo: repo.clone() });
    command.args(arguments).env("NO_COLOR", "1").env_remove("FORCE_COLOR");
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| format!("`{program}` did not start: {error}."))?;
    let group = Group::of(&child);
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let reading = async { tokio::join!(read(stdout, output), read(stderr, output)) };
    let mut reading = std::pin::pin!(reading);
    let status = tokio::select! {
        status = child.wait() => {
            // A process that the test left behind keeps the output open.
            let _ = tokio::time::timeout(Duration::from_millis(500), &mut reading).await;
            status
        }
        _ = &mut reading => child.wait().await,
    };
    drop(group);
    if let Some(stop) = status.as_ref().ok().and_then(|status| memory_stop(memory.as_ref(), *status)) {
        return Err(stop);
    }
    status.map(|status| status.success()).map_err(|error| format!("`{program}` was lost: {error}."))
}

async fn read(source: Option<impl AsyncRead + Unpin>, output: &Arc<Mutex<String>>) {
    let Some(source) = source else { return };
    let mut reader = BufReader::new(source);
    let mut line = Vec::new();
    while matches!(reader.read_until(b'\n', &mut line).await, Ok(1..)) {
        append_plain(&mut lock(output), &String::from_utf8_lossy(&line), TEST_OUTPUT_BYTES);
        line.clear();
    }
}

fn lock(output: &Mutex<String>) -> std::sync::MutexGuard<'_, String> {
    output.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The runners also say that all went well when no test matched.
fn ran_nothing(output: &str) -> bool {
    let mut empty = false;
    for line in output.lines().map(str::trim) {
        if line == "running 0 tests" {
            empty = true;
        } else if line.starts_with("running ") && (line.ends_with(" test") || line.ends_with(" tests")) {
            return false;
        } else if line == "testing: warning: no tests to run" || line.ends_with("[no tests to run]") {
            empty = true;
        } else if let Some(counts) = line.strip_prefix("Tests:").or_else(|| line.strip_prefix("Tests  ")) {
            // Vitest and Jest.
            return counts.contains("skipped") && !counts.contains("passed") && !counts.contains("failed");
        } else if line.starts_with('=') && line.ends_with('=') && line.contains(" in ") {
            // Pytest.
            empty = line.contains("skipped") && !line.contains("passed") && !line.contains("xfailed");
        } else if line == "ℹ pass 0" || line == "# pass 0" {
            empty = true;
        }
    }
    empty
}

#[cfg(test)]
mod test {
    use super::*;

    fn case(script: &str) -> TestCase {
        let command = ["sh", "-c", script].map(String::from).to_vec();
        TestCase { name: "x".into(), path: "x".into(), line: 1, command, cwd: "/".into() }
    }

    fn start(script: &str, limit: Duration) -> Running {
        run(&Toolbox::with_path("/private", "/usr/bin:/bin"), &"repo".into(), &case(script), limit)
    }

    const LONG: Duration = Duration::from_secs(20);

    #[tokio::test]
    async fn a_run_gives_its_states_then_ends() {
        let mut running = start("echo fine", LONG);
        assert_eq!(running.next().await, Some(TestState::Running));
        assert!(matches!(running.next().await, Some(TestState::Passed { .. })));
        assert_eq!((running.next().await, running.output().as_str()), (None, "fine\n"));
    }

    #[tokio::test]
    async fn a_failure_brings_both_outputs_without_color() {
        let mut running = start("printf '\\033[31mbad\\033[0m\\n'; echo worse >&2; exit 1", LONG);
        running.next().await;
        let Some(TestState::Failed { output, .. }) = running.next().await else { panic!("no failure") };
        assert!(output.contains("bad") && output.contains("worse") && !output.contains('\u{1b}'));
    }

    #[tokio::test]
    async fn a_run_without_a_test_is_a_failure() {
        let mut running = start("echo 'running 0 tests'", LONG);
        running.next().await;
        let Some(TestState::Failed { output, .. }) = running.next().await else { panic!("no failure") };
        assert!(output.contains("No test ran"), "{output}");
    }

    #[tokio::test]
    async fn a_timeout_is_a_failure_with_the_output() {
        let mut running = start("echo started; sleep 30", Duration::from_millis(300));
        running.next().await;
        let Some(TestState::Failed { output, .. }) = running.next().await else { panic!("no failure") };
        assert!(output.starts_with("started") && output.contains("did not finish"), "{output}");
    }

    #[tokio::test]
    async fn a_cancel_kills_the_whole_group() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("late");
        let mut running = start(&format!("echo go; (sleep 1; touch {}) & wait", file.display()), LONG);
        running.next().await;
        while running.output().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        running.cancel();
        assert_eq!(running.next().await, None);
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert!(!file.exists());
    }

    #[tokio::test]
    async fn a_process_left_behind_does_not_block_the_end() {
        let mut running = start("sleep 30 & echo done", LONG);
        running.next().await;
        let before = Instant::now();
        assert!(matches!(running.next().await, Some(TestState::Passed { .. })));
        assert!(before.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_missing_program_says_what_to_do() {
        let mut missing = case("");
        missing.command = vec!["node_modules/.bin/jest".into()];
        let mut running = run(&Toolbox::with_path("/private", ""), &"repo".into(), &missing, LONG);
        running.next().await;
        let Some(TestState::Failed { output, .. }) = running.next().await else { panic!("no failure") };
        assert!(output.contains("not installed"));
    }

    #[test]
    fn a_run_without_a_test_is_seen() {
        for output in [
            "ok  \tdemo\t0.1s [no tests to run]",
            "running 0 tests\n\ntest result: ok. 0 passed",
            " Test Files  1 skipped (1)\n      Tests  2 skipped (2)\n",
            "Tests:       2 skipped, 2 total",
            "===== 1 skipped in 0.01s =====",
            "ℹ tests 0\nℹ pass 0\nℹ fail 0",
        ] {
            assert!(ran_nothing(output), "{output}");
        }
        for output in [
            "ok  \tdemo\t0.1s",
            "running 1 test\ntest a ... ok",
            "      Tests  1 passed | 2 skipped (3)\n",
            "Tests:       2 skipped, 1 passed, 3 total",
            "===== 1 passed, 1 skipped in 0.01s =====",
            "ℹ tests 1\nℹ pass 1\nℹ fail 0",
        ] {
            assert!(!ran_nothing(output), "{output}");
        }
    }
}
