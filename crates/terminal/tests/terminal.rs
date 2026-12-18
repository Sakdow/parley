#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use protocol::{TerminalFrame, TerminalRun};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use terminal::{Event, FRAME, Key, Modifiers, Options, Shell, Terminal, encode_key};

const PATIENCE: Duration = Duration::from_secs(20);

/// Does the work of a window: it keeps the last rows and the events.
struct Window {
    terminal: Option<Terminal>,
    received: Receiver<(Instant, Event)>,
    frame: TerminalFrame,
    rows: Vec<Vec<TerminalRun>>,
    frames: Vec<Instant>,
    events: Vec<Event>,
    folder: TempDir,
}

impl Window {
    fn run(script: &str) -> Self {
        Self::open("/bin/sh", &["-c", script], 80, 24)
    }

    fn open(program: &str, args: &[&str], cols: u16, rows: u16) -> Self {
        let args = args.iter().map(|arg| arg.to_string()).collect();
        Self::start(Some(Shell { program: program.into(), args }), cols, rows)
    }

    fn start(shell: Option<Shell>, cols: u16, rows: u16) -> Self {
        let folder = tempfile::tempdir().unwrap();
        for file in [".zshrc", ".bashrc"] {
            std::fs::write(folder.path().join(file), "").unwrap();
        }
        let home = folder.path().to_str().unwrap().to_owned();
        let (send, received) = channel();
        let options = Options {
            cwd: folder.path().into(),
            shell,
            env: vec![("HOME".into(), home.clone()), ("ZDOTDIR".into(), home), ("PS1".into(), "$ ".into())],
            cols,
            rows,
            history: 1_000,
            group: None,
        };
        let terminal = Terminal::open(options, move |event| drop(send.send((Instant::now(), event)))).unwrap();
        Self {
            terminal: Some(terminal),
            received,
            frame: Default::default(),
            rows: vec![],
            frames: vec![],
            events: vec![],
            folder,
        }
    }

    fn terminal(&self) -> &Terminal {
        self.terminal.as_ref().unwrap()
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let limit = Instant::now() + PATIENCE;
        while !done(self) {
            let left = limit.saturating_duration_since(Instant::now());
            match self.received.recv_timeout(left) {
                Ok((at, event)) => self.apply(at, event),
                Err(_) => panic!("nothing showed {what:?}. The screen is:\n{}\n{:?}", self.text(), self.events),
            }
        }
    }

    fn until_text(&mut self, text: &str) {
        self.until(text, |window| window.text().contains(text));
    }

    fn until_exit(&mut self) -> Option<i32> {
        self.until("the exit", |window| matches!(window.events.last(), Some(Event::Exited(_))));
        match self.events.last() {
            Some(Event::Exited(code)) => *code,
            _ => None,
        }
    }

    fn apply(&mut self, at: Instant, event: Event) {
        let Event::Frame(frame) = event else { return self.events.push(event) };
        self.frames.push(at);
        self.rows.resize(frame.rows.into(), vec![]);
        for (row, runs) in &frame.lines {
            self.rows[usize::from(*row)].clone_from(runs);
        }
        self.frame = frame;
    }

    fn text(&self) -> String {
        let line = |runs: &Vec<TerminalRun>| runs.iter().map(|run| run.text.as_str()).collect::<String>();
        self.rows.iter().map(line).collect::<Vec<_>>().join("\n").trim_end().to_owned()
    }

    fn assert_same_as_full_frame(&self) {
        let full = self.terminal().full_frame();
        let rows: Vec<_> = full.lines.iter().map(|(_, runs)| runs.clone()).collect();
        assert_eq!(rows, self.rows);
        assert_eq!(
            (full.cursor, full.history, full.title),
            (self.frame.cursor, self.frame.history, self.frame.title.clone())
        );
    }
}

fn pids(text: &str) -> Vec<u32> {
    text.split_whitespace().filter_map(|word| word.strip_prefix("pid=")?.parse().ok()).collect()
}

fn alive(pid: u32) -> bool {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    !stat.is_empty() && !stat.contains(") Z ")
}

fn assert_dead(pids: &[u32], count: usize) {
    if !Path::new("/proc/self/stat").exists() {
        return eprintln!("skipped: this system has no /proc");
    }
    assert_eq!(pids.len(), count, "the script must print its processes");
    let limit = Instant::now() + Duration::from_secs(5);
    while pids.iter().any(|pid| alive(*pid)) {
        assert!(Instant::now() < limit, "a process of the terminal is still alive");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_command_gives_its_output_and_its_exit_code() {
    let mut window = Window::run("echo $TERM $COLORTERM; pwd; printf '\\033[31mred\\033[0m'; exit 3");
    assert_eq!(window.until_exit(), Some(3));
    let folder = window.folder.path().to_str().unwrap().to_owned();
    assert_eq!(window.text(), format!("xterm-256color truecolor\n{folder}\nred"));
    window.assert_same_as_full_frame();
}

#[test]
fn a_signal_gives_no_exit_code() {
    assert_eq!(Window::run("kill -KILL $$").until_exit(), None);
}

#[test]
fn a_wrong_folder_or_program_is_an_error() {
    let options = |cwd: &str, program: &str| Options {
        cwd: cwd.into(),
        shell: Some(Shell { program: program.into(), args: vec![] }),
        env: vec![],
        cols: 80,
        rows: 24,
        history: 0,
        group: None,
    };
    let error = Terminal::open(options("/missing/folder", "/bin/sh"), |_| {}).unwrap_err();
    assert!(error.to_string().contains("/missing/folder does not exist"), "{error}");
    let error = Terminal::open(options("/", "/missing/program"), |_| {}).unwrap_err();
    assert!(error.to_string().contains("/missing/program"), "{error}");
}

#[test]
fn the_shell_of_the_user_reads_keys_and_the_new_size() {
    let mut window = Window::start(None, 80, 24);
    window.terminal().type_bytes("echo $((40+2))");
    window.terminal().type_bytes(encode_key(Key::Enter, Modifiers::default(), window.terminal().modes()));
    window.until_text("\n42");

    window.terminal().resize(100, 30);
    window.terminal().type_bytes("stty size\r");
    window.until_text("\n30 100");
    assert_eq!((window.frame.cols, window.frame.rows), (100, 30));

    window.terminal().type_bytes("exit 5\r");
    assert_eq!(window.until_exit(), Some(5));
    window.assert_same_as_full_frame();
}

#[test]
fn close_stops_the_processes_that_ignore_the_hangup() {
    let script =
        "trap '' HUP; sleep 1000 & echo pid=$!; (nohup sleep 1001 >/dev/null 2>&1 & echo pid=$!); echo pid=$$; wait";
    let mut window = Window::run(script);
    window.until("three processes", |window| pids(&window.text()).len() == 3);
    let pids = pids(&window.text());
    assert!(pids.iter().all(|pid| alive(*pid)));
    let start = Instant::now();
    window.terminal.take().unwrap().close();
    println!("close with processes that ignore the hangup: {:?}", start.elapsed());
    assert_dead(&pids, 3);
}

#[test]
fn a_drop_stops_the_processes() {
    let mut window = Window::run("sleep 1000 & echo pid=$!; echo pid=$$; wait");
    window.until("two processes", |window| pids(&window.text()).len() == 2);
    let start = Instant::now();
    drop(window.terminal.take());
    println!("drop: {:?}", start.elapsed());
    assert_dead(&pids(&window.text()), 2);
}

#[test]
fn the_jobs_stop_when_the_shell_ends() {
    let mut window = Window::run("sleep 1000 & echo pid=$!; exit 0");
    assert_eq!(window.until_exit(), Some(0));
    assert_dead(&pids(&window.text()), 1);
}

#[test]
fn an_ended_terminal_still_scrolls() {
    let mut window = Window::run("seq 1 100; echo end");
    window.until_exit();
    assert_eq!(window.frame.history, 78);
    window.terminal().scroll(1_000);
    window.until("the first row", |window| window.text().starts_with("1\n2\n"));
    assert_eq!((window.frame.history, window.frame.cursor), (0, None));
    window.terminal().scroll(-1_000);
    window.until_text("\n100\nend");
    window.assert_same_as_full_frame();
}

#[test]
fn a_key_moves_the_view_to_the_last_row() {
    let mut window = Window::run("seq 1 100; cat");
    window.until_text("\n100");
    window.terminal().scroll(50);
    window.until("older rows", |window| !window.text().contains("\n100"));
    window.terminal().type_bytes("typed");
    window.until_text("\n100\ntyped");
}

#[test]
fn selection_reads_wrapped_rows_and_the_history() {
    let mut window = Window::open("/bin/sh", &["-c", "seq 1 20; printf 'abcdefghijkl'; cat"], 10, 5);
    window.until_text("\nkl");
    let terminal = window.terminal();
    assert_eq!(terminal.selection_text((2, 3), (0, 4)), "cdefghijk", "a wrapped row has no line break");
    assert_eq!(terminal.selection_text((0, 4), (2, 3)), "cdefghijk", "the order is free");
    assert_eq!(terminal.selection_text((0, 1), (9, 2)), "19\n20");
    assert_eq!(terminal.selection_text((0, -2), (9, -1)), "16\n17");
    assert!(terminal.selection_text((0, i32::MIN), (u16::MAX, i32::MAX)).starts_with("1\n2\n3"));
    terminal.scroll(2);
    window.until_text("17\n");
    assert_eq!(window.terminal().selection_text((0, 0), (9, 0)), "16");
}

#[test]
fn a_program_sends_its_title_a_bell_and_a_text_for_the_clipboard() {
    let mut window = Window::run(
        "printf '\\033]0;the title\\007\\007\\007\\033]52;c;aGVsbG8=\\007'; sleep 0.05; printf '\\033]52;c;?\\007\\033[?2004h'; sleep 0.05; cat",
    );
    window.until("the modes", |window| window.terminal().modes().bracketed_paste);
    assert_eq!(
        window.events,
        [Event::Title(Some("the title".into())), Event::Clipboard("hello".into()), Event::Bell],
        "the program cannot read the clipboard"
    );
    assert_eq!(window.terminal().full_frame().title.as_deref(), Some("the title"));
}

#[test]
fn the_terminal_answers_the_questions_of_a_program() {
    let mut window = Window::run(
        "stty raw -echo; printf 'ab\\033[6n'; answer=$(dd bs=1 count=6 2>/dev/null | tr -d '\\033'); stty sane; echo \" $answer\"",
    );
    window.until_exit();
    assert_eq!(window.text(), "ab [1;3R");
}

#[test]
fn a_full_screen_program_reads_the_arrows() {
    if std::process::Command::new("less").arg("--version").output().is_err() {
        return eprintln!("skipped: less is not installed");
    }
    let mut window = Window::run("seq 1 100 | LESS= less; echo back");
    window.until("the first page", |window| window.text().starts_with("1\n2\n") && window.text().ends_with(':'));
    let modes = window.terminal().modes();
    assert!(modes.alt_screen && modes.app_cursor, "{modes:?}");

    window.terminal().type_bytes(encode_key(Key::Down, Modifiers::default(), modes));
    window.until("the next row", |window| window.text().starts_with("2\n3\n"));
    window.terminal().type_bytes(encode_key(Key::End, Modifiers::default(), modes));
    window.until_text("\n100");
    window.terminal().type_bytes("q");
    window.until_exit();
    assert_eq!(window.text(), "back", "the main screen has no trace of the program");
    assert!(!window.terminal().modes().alt_screen);
}

#[test]
fn a_synchronized_update_without_an_end_shows_after_a_delay() {
    let mut window = Window::run("printf '\\033[?2026hlate'; cat");
    window.until_text("late");
}

#[test]
fn frames_have_a_distance() {
    let mut window = Window::run("while :; do echo $((n+=1)); done");
    window.until("30 frames", |window| window.frames.len() >= 30);
    let shortest = window.frames.windows(2).map(|pair| pair[1] - pair[0]).min().unwrap();
    println!("shortest time between two frames: {shortest:?}");
    assert!(shortest > FRAME - Duration::from_millis(1), "{shortest:?}");
}

fn resident_bytes() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"));
    line.and_then(|line| line.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024
}

#[test]
fn a_fast_program_does_not_block_the_caller_or_fill_the_memory() {
    let memory = resident_bytes();
    let start = Instant::now();
    let mut window = Window::open("/bin/sh", &["-c", "seq 1 200000"], 120, 40);
    let mut slowest = Duration::ZERO;
    while !matches!(window.events.last(), Some(Event::Exited(_))) {
        assert!(start.elapsed() < PATIENCE);
        let call = Instant::now();
        window.terminal().type_bytes("x");
        window.terminal().scroll(0);
        slowest = slowest.max(call.elapsed());
        while let Ok((at, event)) = window.received.recv_timeout(Duration::from_millis(1)) {
            window.apply(at, event);
        }
    }
    let duration = start.elapsed();
    let growth = resident_bytes().saturating_sub(memory);
    println!("200 000 rows: {duration:?}, {} frames, slowest call {slowest:?}, {growth} bytes", window.frames.len());
    assert!(window.text().contains("\n199999\n200000"), "{}", window.text());
    window.assert_same_as_full_frame();
    assert!(window.frames.len() as u128 <= duration.as_millis() / FRAME.as_millis() + 2);
    assert!(slowest < Duration::from_millis(50), "{slowest:?}");
    assert!(growth < 64 * 1024 * 1024, "{growth}");
}

#[test]
fn many_terminals_run_at_the_same_time() {
    let windows: Vec<_> = (0..6).map(|index| Window::run(&format!("seq 1 2000; echo end-{index}"))).collect();
    for (index, mut window) in windows.into_iter().enumerate() {
        assert_eq!(window.until_exit(), Some(0));
        assert!(window.text().ends_with(&format!("\n2000\nend-{index}")));
    }
}
