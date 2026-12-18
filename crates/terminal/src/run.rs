use crate::{Event, FRAME, Size, frame, session};
use alacritty_terminal::Term;
use alacritty_terminal::event::{Event as TermEvent, EventListener};
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::ClipboardType;
use alacritty_terminal::tty::Pty;
use alacritty_terminal::vte::ansi::Processor;
use group::Group;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::OwnedFd;
use rustix::process::Pid;
use rustix::termios::{Winsize, tcsetwinsize};
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

const READ: usize = 64 * 1024;
/// After its end, a program can leave a job that writes without a stop.
const LAST_OUTPUT: usize = 1024 * 1024;
/// A file full of questions to the terminal must not fill the memory with answers that nobody reads.
const ANSWERS: usize = 64 * 1024;
const TITLE: usize = 256;
/// The time between two looks at a program that gives no signal of its state.
const TICK: Duration = Duration::from_millis(50);

pub(crate) enum Order {
    Type(Vec<u8>),
    Resize(Size),
    Scroll(i32),
    Close,
}

pub(crate) struct Screen {
    pub term: Term<Outbox>,
    pub title: Option<String>,
}

/// Keeps the events of the grid until the lock on the screen is free.
pub(crate) struct Outbox(pub Sender<TermEvent>);

impl EventListener for Outbox {
    fn send_event(&self, event: TermEvent) {
        let _ = self.0.send(event);
    }
}

struct Program {
    pty: Pty,
    pid: Pid,
    /// Readable when the program ends.
    exit: Option<OwnedFd>,
    group: Option<Group>,
    /// No process has the terminal open now. A read fails immediately, so a wait on it does not wait.
    hung: bool,
}

#[derive(Default)]
struct Ready {
    output: bool,
    exit: bool,
}

pub(crate) struct Runner<F> {
    program: Option<Program>,
    screen: Arc<FairMutex<Screen>>,
    orders: Receiver<Order>,
    woken: UnixStream,
    inbox: Receiver<TermEvent>,
    on_event: F,
    parser: Processor,
    to_write: VecDeque<u8>,
    frames: frame::Frames,
    dirty: bool,
    next_frame: Instant,
    buffer: Vec<u8>,
}

impl<F: Fn(Event)> Runner<F> {
    pub fn new(
        (pty, group): (Pty, Option<Group>),
        screen: Arc<FairMutex<Screen>>,
        orders: Receiver<Order>,
        woken: UnixStream,
        inbox: Receiver<TermEvent>,
        on_event: F,
    ) -> Self {
        let pid = Pid::from_child(pty.child());
        let program = Program { pid, exit: exit_signal(pid), group, hung: false, pty };
        Self {
            program: Some(program),
            screen,
            orders,
            woken,
            inbox,
            on_event,
            parser: Processor::new(),
            to_write: VecDeque::new(),
            frames: Default::default(),
            dirty: true,
            next_frame: Instant::now(),
            buffer: vec![0; READ],
        }
    }

    pub fn run(mut self) {
        while let Some(ready) = self.wait() {
            if !self.obey() {
                break;
            }
            if ready.output {
                self.read();
            }
            self.write();
            self.end_late_update();
            if ready.exit {
                self.finish();
            }
            if self.dirty && Instant::now() >= self.next_frame {
                self.publish();
            }
        }
        if let Some(program) = self.program.take() {
            session::end(program.pid);
        }
    }

    fn wait(&mut self) -> Option<Ready> {
        let now = Instant::now();
        let mut limit = self.dirty.then_some(self.next_frame);
        let mut sooner = |at: Instant| limit = Some(limit.map_or(at, |limit| limit.min(at)));
        if let Some(at) = self.parser.sync_timeout().sync_timeout() {
            sooner(at);
        }
        let mut fds = vec![PollFd::new(&self.woken, PollFlags::IN)];
        if let Some(program) = &self.program {
            if program.hung || program.exit.is_none() {
                sooner(now + TICK);
            }
            if let Some(exit) = &program.exit {
                fds.push(PollFd::new(exit, PollFlags::IN));
            }
            if !program.hung {
                let writes = if self.to_write.is_empty() { PollFlags::empty() } else { PollFlags::OUT };
                fds.push(PollFd::new(program.pty.file(), PollFlags::IN | writes));
            }
        }
        let timeout = limit.and_then(|limit| Timespec::try_from(limit.saturating_duration_since(now)).ok());
        match poll(&mut fds, timeout.as_ref()) {
            Ok(_) | Err(rustix::io::Errno::INTR) => {}
            Err(error) => {
                tracing::error!(code = "terminal.wait", %error, "The wait on a terminal failed. The terminal stops.");
                return None;
            }
        }

        let fired = |fd: &PollFd<'_>| !fd.revents().is_empty();
        let woken = fired(&fds[0]);
        let mut ready = Ready::default();
        if let Some(program) = &self.program {
            let watched = program.exit.is_some();
            ready.exit = !watched || fired(&fds[1]);
            ready.output = program.hung || fds.get(1 + usize::from(watched)).is_some_and(fired);
        }
        if woken {
            let mut bytes = [0; 256];
            while (&self.woken).read(&mut bytes).is_ok_and(|read| read == bytes.len()) {}
        }
        Some(ready)
    }

    /// Returns `false` if the terminal must close.
    fn obey(&mut self) -> bool {
        let (mut size, mut scroll, mut typed) = (None, 0_i32, false);
        loop {
            match self.orders.try_recv() {
                Ok(Order::Type(bytes)) => {
                    typed |= !bytes.is_empty();
                    self.to_write.extend(bytes);
                }
                Ok(Order::Resize(new)) => size = Some(new),
                Ok(Order::Scroll(lines)) => scroll = scroll.saturating_add(lines),
                Ok(Order::Close) | Err(TryRecvError::Disconnected) => return false,
                Err(TryRecvError::Empty) => break,
            }
        }
        if size.is_none() && scroll == 0 && !typed {
            return true;
        }

        let mut screen = self.screen.lock();
        let before = screen.term.grid().display_offset();
        if let Some(size) = size {
            screen.term.resize(size);
            self.dirty = true;
        }
        screen.term.scroll_display(Scroll::Delta(scroll));
        if typed {
            screen.term.scroll_display(Scroll::Bottom);
        }
        self.dirty |= screen.term.grid().display_offset() != before;
        drop(screen);

        if let (Some(size), Some(program)) = (size, &self.program) {
            let size = Winsize { ws_row: size.rows, ws_col: size.cols, ws_xpixel: 0, ws_ypixel: 0 };
            if let Err(error) = tcsetwinsize(program.pty.file(), size) {
                tracing::warn!(%error, "A terminal did not get its new size.");
            }
        }
        true
    }

    /// Returns the number of bytes read.
    fn read(&mut self) -> usize {
        let Some(program) = &mut self.program else { return 0 };
        let mut filled = 0;
        program.hung = false;
        while filled < self.buffer.len() {
            match program.pty.file().read(&mut self.buffer[filled..]) {
                Ok(0) => program.hung = true,
                Ok(read) => {
                    filled += read;
                    continue;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => program.hung = error.kind() != ErrorKind::WouldBlock,
            }
            break;
        }
        if filled > 0 {
            self.parser.advance(&mut self.screen.lock().term, &self.buffer[..filled]);
            self.dirty |= self.parser.sync_bytes_count() < filled;
            self.handle_events();
        }
        filled
    }

    fn write(&mut self) {
        let Some(program) = &self.program else { return self.to_write.clear() };
        while !self.to_write.is_empty() {
            match program.pty.file().write(self.to_write.as_slices().0) {
                Ok(written) => drop(self.to_write.drain(..written)),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => return,
                Err(_) => self.to_write.clear(),
            }
        }
    }

    /// A program that starts a synchronized update and does not end it must not stop the screen.
    fn end_late_update(&mut self) {
        if self.parser.sync_timeout().sync_timeout().is_some_and(|at| at <= Instant::now()) {
            self.parser.stop_sync(&mut self.screen.lock().term);
            self.dirty = true;
            self.handle_events();
        }
    }

    fn handle_events(&mut self) {
        let mut bell = false;
        for event in self.inbox.try_iter() {
            match event {
                TermEvent::PtyWrite(answer) if self.to_write.len() < ANSWERS => self.to_write.extend(answer.bytes()),
                TermEvent::ColorRequest(index, answer) if self.to_write.len() < ANSWERS => {
                    let color = self.screen.lock().term.colors()[index].or_else(|| frame::fixed_color(index));
                    self.to_write.extend(color.map(|color| answer(color)).unwrap_or_default().bytes());
                }
                TermEvent::Title(title) => {
                    let title: String = title.chars().filter(|char| !char.is_control()).take(TITLE).collect();
                    self.screen.lock().title = Some(title.clone());
                    (self.on_event)(Event::Title(Some(title)));
                }
                TermEvent::ResetTitle => {
                    self.screen.lock().title = None;
                    (self.on_event)(Event::Title(None));
                }
                TermEvent::ClipboardStore(ClipboardType::Clipboard, text) => (self.on_event)(Event::Clipboard(text)),
                TermEvent::Bell => bell = true,
                _ => {}
            }
        }
        if bell {
            (self.on_event)(Event::Bell);
        }
    }

    fn publish(&mut self) {
        self.dirty = false;
        let mut screen = self.screen.lock();
        let Screen { term, title } = &mut *screen;
        let frame = self.frames.next(term, title.as_deref());
        drop(screen);
        if let Some(frame) = frame {
            self.next_frame = Instant::now() + FRAME;
            (self.on_event)(Event::Frame(frame));
        }
    }

    /// Gives the last output and the exit code if the program ended.
    fn finish(&mut self) {
        let Some(program) = &self.program else { return };
        let Some(code) = session::exit_code(program.pid) else { return };
        if let Some(group) = &program.group {
            group.ended(session::is_killed(program.pid));
        }
        let mut total = 0;
        while total < LAST_OUTPUT {
            match self.read() {
                0 => break,
                read => total += read,
            }
            if self.dirty && Instant::now() >= self.next_frame {
                self.publish();
            }
        }
        self.parser.stop_sync(&mut self.screen.lock().term);
        self.handle_events();
        std::thread::sleep(self.next_frame.saturating_duration_since(Instant::now()));
        self.publish();
        (self.on_event)(Event::Exited(code));
        if let Some(program) = self.program.take() {
            session::end(program.pid);
        }
    }
}

#[cfg(target_os = "linux")]
fn exit_signal(pid: Pid) -> Option<OwnedFd> {
    rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()).ok()
}

#[cfg(not(target_os = "linux"))]
fn exit_signal(_: Pid) -> Option<OwnedFd> {
    None
}
