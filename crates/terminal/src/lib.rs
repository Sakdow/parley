//! Terminals of the engine. Each terminal has one thread that reads the program, updates the grid and calls `on_event`.
//!
//! - [`Terminal::open`] starts a shell. [`Event::Frame`] gives the rows that changed.
//! - [`Terminal::full_frame`] gives the complete screen to a window that connects later.
//! - [`encode_key`] and [`encode_paste`] make the bytes for [`Terminal::type_bytes`] from a key and the current [`Modes`].
//!
//! A row of a frame replaces the complete row. Its blank end is absent. A wide character is one character of the text and
//! uses two columns. Bit 32 of the style is [`REVERSED_DEFAULT`].

mod frame;
mod run;
mod session;

pub use protocol::REVERSED_DEFAULT;
pub use protocol::keys::{Key, Modes, Modifiers, Mouse, encode_key, encode_paste};

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::tty;
use anyhow::{Context, Result, ensure};
use group::Group;
use protocol::TerminalFrame;
use run::{Order, Outbox, Runner, Screen};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The shortest time between two frames, one frame of a 144 Hz window.
pub const FRAME: Duration = Duration::from_millis(7);

/// A good value for [`Options::history`]. 5 000 rows of 120 columns use 14 MB.
pub const HISTORY: usize = 5_000;

const CLOSE_LIMIT: Duration = Duration::from_secs(2);
const MIN_COLS: u16 = 2;
const MAX_COLS: u16 = 1_000;
const MAX_ROWS: u16 = 500;

#[derive(Debug)]
pub struct Options {
    pub cwd: PathBuf,
    /// `None` starts the shell of the user.
    pub shell: Option<Shell>,
    /// Added to the environment of the engine.
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
    /// The maximum number of rows above the screen.
    pub history: usize,
    /// The limit of memory of the shell and of its jobs.
    pub group: Option<Group>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Frame(TerminalFrame),
    /// `None` if the program gives up its title.
    Title(Option<String>),
    Bell,
    /// The program asks to put this text in the clipboard.
    Clipboard(String),
    /// The program ended by itself. The code is `None` if a signal stopped it. Nothing follows a call to `close`.
    Exited(Option<i32>),
}

/// A shell and its grid. After the program ends, the grid stays and you can scroll it.
pub struct Terminal {
    orders: Sender<Order>,
    wake: UnixStream,
    screen: Arc<FairMutex<Screen>>,
    thread: Option<JoinHandle<()>>,
}

impl Terminal {
    /// Starts the program. `on_event` runs on the thread of the terminal. If it is slow, the program waits.
    #[tracing::instrument(skip_all, fields(cols = options.cols, rows = options.rows, history = options.history))]
    pub fn open(options: Options, on_event: impl Fn(Event) + Send + 'static) -> Result<Self> {
        ensure!(
            options.cwd.is_dir(),
            "The folder {} does not exist. Open the terminal in another folder.",
            options.cwd.display()
        );
        let size = Size::new(options.cols, options.rows);
        let program = options.shell.as_ref().map_or("the shell of the user", |shell| &shell.program).to_owned();
        let lost = || format!("The program did not start: {program}. Make sure that it is installed.");
        let shell = match &options.group {
            Some(group) => Some(grouped(options.shell, group, &options.env).with_context(lost)?),
            None => options.shell,
        };
        let pty = tty::new(&pty_options(shell, options.env, options.cwd), size.window(), 0).with_context(lost)?;

        let (outbox, inbox) = mpsc::channel();
        let config = term::Config { scrolling_history: options.history, ..Default::default() };
        let screen = Arc::new(FairMutex::new(Screen { term: Term::new(config, &size, Outbox(outbox)), title: None }));
        let (orders, received) = mpsc::channel();
        let (wake, woken) = UnixStream::pair().context("The terminal did not get a local socket.")?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;

        let runner = Runner::new((pty, options.group), screen.clone(), received, woken, inbox, on_event);
        let thread = std::thread::Builder::new()
            .name("terminal".into())
            .spawn(move || runner.run())
            .context("The thread of the terminal did not start.")?;
        Ok(Self { orders, wake, screen, thread: Some(thread) })
    }

    /// Sends bytes to the program and returns immediately. The view goes back to the last row.
    pub fn type_bytes(&self, bytes: impl Into<Vec<u8>>) {
        self.order(Order::Type(bytes.into()));
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        self.order(Order::Resize(Size::new(cols, rows)));
    }

    /// Moves the view. A positive number shows older rows.
    pub fn scroll(&self, lines: i32) {
        self.order(Order::Scroll(lines));
    }

    /// The text between two cells, both included. A cell is a column and a row of the visible part. A negative row is
    /// above the visible part. The order of the two cells is free.
    pub fn selection_text(&self, from: (u16, i32), to: (u16, i32)) -> String {
        let screen = self.screen.lock();
        let grid = screen.term.grid();
        let offset = grid.display_offset() as i32;
        let point = |(col, row): (u16, i32)| {
            let line = row.saturating_sub(offset).clamp(grid.topmost_line().0, grid.bottommost_line().0);
            Point::new(Line(line), Column(usize::from(col)).min(grid.last_column()))
        };
        let (from, to) = (point(from), point(to));
        screen.term.bounds_to_string(from.min(to), from.max(to))
    }

    /// The complete screen. The next [`Event::Frame`] stays correct for a window that starts from this frame.
    #[tracing::instrument(skip_all)]
    pub fn full_frame(&self) -> TerminalFrame {
        let screen = self.screen.lock();
        frame::full(&screen.term, screen.title.clone())
    }

    pub fn modes(&self) -> Modes {
        frame::modes(*self.screen.lock().term.mode())
    }

    /// Stops the program and all the processes of its session, then waits for their end. This takes some milliseconds,
    /// or 300 ms if a process ignores the hangup signal. A drop does the same work without the wait.
    #[tracing::instrument(skip_all)]
    pub fn close(mut self) {
        self.order(Order::Close);
        let Some(thread) = self.thread.take() else { return };
        let limit = Instant::now() + CLOSE_LIMIT;
        while !thread.is_finished() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn order(&self, order: Order) {
        if self.orders.send(order).is_ok() {
            // A full socket means that the thread already has a reason to wake.
            let _ = (&self.wake).write(&[0]);
        }
    }
}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal").finish_non_exhaustive()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.order(Order::Close);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl Size {
    fn new(cols: u16, rows: u16) -> Self {
        Self { cols: cols.clamp(MIN_COLS, MAX_COLS), rows: rows.clamp(1, MAX_ROWS) }
    }

    fn window(self) -> WindowSize {
        WindowSize { num_lines: self.rows, num_cols: self.cols, cell_width: 0, cell_height: 0 }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.rows.into()
    }

    fn columns(&self) -> usize {
        self.cols.into()
    }
}

/// The command that puts the shell in its group. `None` if the shell does not exist.
fn grouped(shell: Option<Shell>, group: &Group, env: &[(String, String)]) -> Option<Shell> {
    let shell = shell.unwrap_or_else(|| Shell { program: user_shell(), args: Vec::new() });
    let path = env.iter().find(|(name, _)| name == "PATH").map(|(_, path)| path.as_str());
    let found = group::find(&shell.program, path)?.to_string_lossy().into_owned();
    let mut words = group.prefix().iter().cloned();
    let program = words.next()?;
    Some(Shell { program, args: words.chain([found]).chain(shell.args).collect() })
}

/// The shell that the user chose for this session, or the one of the account.
fn user_shell() -> String {
    let of_account = || {
        let me = rustix::process::getuid().as_raw().to_string();
        let text = std::fs::read_to_string("/etc/passwd").ok()?;
        let line = text.lines().find(|line| line.split(':').nth(2) == Some(me.as_str()))?;
        line.rsplit(':').next().filter(|shell| !shell.is_empty()).map(str::to_owned)
    };
    std::env::var("SHELL").ok().or_else(of_account).unwrap_or_else(|| "/bin/sh".into())
}

fn pty_options(shell: Option<Shell>, env: Vec<(String, String)>, cwd: PathBuf) -> tty::Options {
    // An engine that starts from the terminal of an editor inherits `TERM_PROGRAM`, and programs then look for this editor.
    let defaults = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "")];
    let mut all: std::collections::HashMap<String, String> =
        defaults.into_iter().map(|(name, value)| (name.into(), value.into())).collect();
    all.insert("PWD".into(), cwd.to_string_lossy().into_owned());
    all.extend(env);
    tty::Options {
        shell: shell.map(|shell| tty::Shell::new(shell.program, shell.args)),
        working_directory: Some(cwd),
        drain_on_exit: true,
        env: all,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_stays_in_the_limits_of_the_grid() {
        assert_eq!(Size::new(0, 0), Size { cols: MIN_COLS, rows: 1 });
        assert_eq!(Size::new(80, 24), Size { cols: 80, rows: 24 });
        assert_eq!(Size::new(u16::MAX, u16::MAX), Size { cols: MAX_COLS, rows: MAX_ROWS });
    }

    #[test]
    fn the_caller_can_replace_the_default_environment() {
        let options = pty_options(None, vec![("TERM".into(), "dumb".into())], "/tmp".into());
        assert_eq!(options.env["TERM"], "dumb");
        assert_eq!(options.env["COLORTERM"], "truecolor");
        assert_eq!(options.env["PWD"], "/tmp");
        assert_eq!(options.shell, None);
    }

    #[test]
    fn terminal_moves_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<Terminal>();
    }
}
