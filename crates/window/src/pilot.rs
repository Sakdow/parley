//! The real app without a display, for a person or an agent that tries it. Lines come from a socket and text goes back.
//! An answer ends with a line that has one dot.

use anyhow::{Context as _, Result, bail};
use async_channel::Sender;
use gpui_kit::{
    AnyWindowHandle, App, Bounds, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollEvent, Window, point, px,
    test::{ElementSnapshot, TestEventExt as _, TestQueryExt as _, TestWindowExt as _},
};
use jiff::tz::TimeZone;
use protocol::Command;
use stage::Stage;
use std::{
    fmt::Write as _,
    io::{self, BufRead as _, BufReader, Write as _},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use ui::Look;
use window::{
    client::{Ask as _, Client, Incoming, Link},
    link,
};

const STEP: Duration = Duration::from_millis(8);
const LIMIT: Duration = Duration::from_secs(120);
const HELP: &str = "\
find <words>          the elements with these words in their label, value or path
texts [words]         the texts on the screen
click <target>        target: words of a label or of a path, or `x,y`. `#2 words` takes the second match
double, menu, hover <target>
scroll <target> <lines>
drag <x,y> <x,y>
type <text>           `\\n` gives a new line
key <keys>            for example `key ctrl-k down enter`
until <words>         waits for a text. `gone <words>` waits for its end
wait <milliseconds>
shot <file>           an image of the window
send <json>           a command of the protocol
windows, window <n>, quit";

/// Runs until `quit`. The loop has the thread of the windows, so all the work of the interface is in one place.
pub fn run(socket: &Path, folder: PathBuf, engine: PathBuf) -> Result<()> {
    let mut pilot = Pilot::new(folder, engine)?;
    // rules: allow(frame) the pilot has no display and draws no frame
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket).with_context(|| format!("cannot open {}", socket.display()))?;
    let (sender, requests) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let sender = sender.clone();
            thread::spawn(move || {
                let Ok(lines) = stream.try_clone() else { return };
                for line in BufReader::new(lines).lines().map_while(Result::ok) {
                    let Ok(out) = stream.try_clone() else { return };
                    let _ = sender.send((line, out));
                }
            });
        }
    });
    loop {
        pilot.step();
        while let Ok((line, out)) = requests.try_recv() {
            if line.trim() == "quit" {
                answer(out, "ok")?;
                // rules: allow(frame) the pilot has no display and draws no frame
                let _ = std::fs::remove_file(socket);
                return Ok(());
            }
            let text = pilot.run(&line).unwrap_or_else(|error| format!("error: {error:#}"));
            let _ = answer(out, &text);
        }
    }
}

/// Sends commands to a pilot that runs, and prints its answers.
pub fn tell(socket: &Path, commands: &[&str]) -> Result<()> {
    let mut stream = UnixStream::connect(socket).with_context(|| format!("no pilot at {}", socket.display()))?;
    let mut answers = BufReader::new(stream.try_clone()?).lines();
    for command in commands {
        writeln!(stream, "{command}")?;
        for line in answers.by_ref() {
            let line = line?;
            if line == "." {
                break;
            }
            // rules: allow(print) a command of the terminal gives its result there
            println!("{line}");
        }
    }
    Ok(())
}

fn answer(mut out: UnixStream, text: &str) -> io::Result<()> {
    writeln!(out, "{}\n.", text.trim_end())
}

struct Pilot {
    stage: Stage,
    /// The frames of the engine come on another thread. They enter the window on the thread of the loop.
    frames: Receiver<Incoming>,
    input: Sender<Incoming>,
    last: Instant,
}

impl Pilot {
    fn new(folder: PathBuf, engine: PathBuf) -> Result<Self> {
        let mut stage = Stage::new(Look::default())?;
        let real = stage.update(|cx| link::engine(folder, engine, cx));
        let (frame, frames) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(incoming) = real.input.recv_blocking() {
                if frame.send(incoming).is_err() {
                    return;
                }
            }
        });
        let (input, output) = async_channel::unbounded();
        stage.update(|cx| {
            Client::install(Link { out: real.out, input: output, claim: real.claim }, None, TimeZone::system(), cx);
            window::bind_keys(cx);
            window::open_window(None, None, cx);
        });
        let mut this = Self { stage, frames, input, last: Instant::now() };
        this.choose(0)?;
        Ok(this)
    }

    fn step(&mut self) {
        // rules: allow(frame) the pilot has no display and draws no frame
        thread::sleep(STEP);
        while let Ok(frame) = self.frames.try_recv() {
            let _ = self.input.try_send(frame);
        }
        let now = Instant::now();
        self.stage.wait(now - self.last);
        self.last = now;
    }

    fn pass(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.step();
        }
    }

    /// A view that did not change draws no text again, and only the last frame has its texts.
    fn look<R>(&mut self, read: impl FnOnce(&Window) -> R) -> R {
        self.stage.in_window(|window, _| window.refresh());
        self.stage.in_window(|window, _| read(window))
    }

    fn until(&mut self, done: impl Fn(&Window) -> bool) -> Result<String> {
        let start = Instant::now();
        while start.elapsed() < LIMIT {
            if self.look(&done) {
                return Ok(format!("ok after {} ms", start.elapsed().as_millis()));
            }
            self.step();
        }
        bail!("not in {} s", LIMIT.as_secs())
    }

    fn windows(&mut self) -> Vec<AnyWindowHandle> {
        self.stage.update(|cx: &mut App| cx.windows())
    }

    fn choose(&mut self, index: usize) -> Result<()> {
        let windows = self.windows();
        let window = windows.get(index).with_context(|| format!("there are {} windows", windows.len()))?;
        self.stage.choose(*window);
        Ok(())
    }

    fn run(&mut self, line: &str) -> Result<String> {
        let (name, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        match name {
            "find" => return Ok(self.stage.in_window(|window, _| list(&matches(window, rest)))),
            "texts" => return Ok(self.look(|window| texts(window, rest))),
            "until" => return self.until(|window| shows(window, rest)),
            "gone" => return self.until(|window| !shows(window, rest)),
            "click" => self.press(rest, MouseButton::Left, 1)?,
            "double" => self.press(rest, MouseButton::Left, 2)?,
            "menu" => self.press(rest, MouseButton::Right, 1)?,
            "hover" => self.press(rest, MouseButton::Left, 0)?,
            "scroll" => {
                let (target, lines) = rest.rsplit_once(' ').context("give a target and a number of lines")?;
                let (place, lines) = (self.place(target)?, lines.parse::<f32>()?);
                self.stage.in_window(|window, cx| {
                    window.pointer_move(place, None, cx);
                    let event = ScrollEvent {
                        position: place,
                        delta: ScrollDelta::Pixels(point(px(0.), px(-20. * lines))),
                        ..Default::default()
                    };
                    window.dispatch_event(PlatformInput::Scroll(event), cx);
                });
            }
            "drag" => {
                let (from, to) = rest.split_once(' ').context("give two places")?;
                let (from, to) = (self.place(from)?, self.place(to)?);
                self.stage.in_window(|window, cx| window.drag(from, to, cx));
            }
            "type" => self.stage.write(&rest.replace("\\n", "\n")),
            "key" => rest.split_whitespace().for_each(|key| self.stage.press(key)),
            "wait" => self.pass(Duration::from_millis(rest.parse()?)),
            "shot" => self.stage.save(Path::new(rest))?,
            "send" => {
                let command: Command = serde_json::from_str(rest)?;
                self.stage.update(|cx| cx.command(command));
            }
            "windows" => return Ok(format!("{} windows", self.windows().len())),
            "window" => self.choose(rest.parse()?)?,
            _ => return Ok(HELP.into()),
        }
        self.pass(Duration::from_millis(50));
        Ok("ok".into())
    }

    fn press(&mut self, target: &str, button: MouseButton, count: usize) -> Result<()> {
        let place = self.place(target)?;
        self.stage.in_window(|window, cx| {
            window.pointer_move(place, None, cx);
            for count in 1..=count {
                let (position, modifiers) = (place, window.modifiers());
                let down = MouseDownEvent { button, position, modifiers, click_count: count, first_mouse: false };
                window.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent { button, position, modifiers, click_count: count };
                window.dispatch_event(PlatformInput::MouseUp(up), cx);
            }
        });
        Ok(())
    }

    fn place(&mut self, target: &str) -> Result<Point<Pixels>> {
        if let Some((x, y)) = target.split_once(',')
            && let (Ok(x), Ok(y)) = (x.trim().parse::<f32>(), y.trim().parse::<f32>())
        {
            return Ok(point(px(x), px(y)));
        }
        let (index, words) = match target.strip_prefix('#').and_then(|rest| rest.split_once(' ')) {
            Some((index, words)) => (index.parse::<usize>()?.saturating_sub(1), words),
            None => (0, target),
        };
        self.stage.in_window(|window, _| {
            let found = matches(window, words);
            let exact = found.iter().filter(|element| element.label() == Some(words)).nth(index);
            exact
                .or_else(|| found.get(index))
                .map(ElementSnapshot::bounds)
                .or_else(|| seen(window, words).nth(index))
                .map(|bounds| bounds.center())
                .with_context(|| format!("nothing on the screen has the words {words:?}"))
        })
    }
}

/// Only the names that the app gives. The toolkit adds its views and its own elements between them.
fn path(element: &ElementSnapshot) -> String {
    let names = element.path().iter().map(ToString::to_string);
    let ours = names.skip_while(|name| name != "shell").skip(1);
    ours.filter(|name| !name.starts_with("view-") && !name.contains("::")).collect::<Vec<_>>().join("/")
}

/// French puts a space that does not break before some marks and units. A command has the usual one.
fn plain(text: &str) -> String {
    text.replace(['\u{a0}', '\u{202f}'], " ")
}

/// The smallest elements come first: a click on a row must not go to the list around it.
fn matches(window: &Window, words: &str) -> Vec<ElementSnapshot> {
    let has = |text: Option<&str>| text.is_some_and(|text| plain(text).contains(words));
    let mut found: Vec<_> = window.elements().into_iter().filter(ElementSnapshot::visible).collect();
    found.retain(|element| has(element.label()) || has(element.value()) || path(element).contains(words));
    found.sort_by_key(|element| {
        let size = element.bounds().size;
        (size.width.as_f32() * size.height.as_f32()) as u64
    });
    found
}

fn seen(window: &Window, words: &str) -> impl Iterator<Item = Bounds<Pixels>> {
    gpui_kit::base::test_support::texts(window)
        .into_iter()
        .filter(move |text| text.visible() && plain(text.text()).contains(words))
        .map(|text| text.bounds())
}

fn shows(window: &Window, words: &str) -> bool {
    seen(window, words).next().is_some() || !matches(window, words).is_empty()
}

fn list(found: &[ElementSnapshot]) -> String {
    let mut text = String::new();
    for element in found {
        let bounds = element.bounds();
        let (x, y) = (bounds.center().x.as_f32(), bounds.center().y.as_f32());
        let _ = write!(text, "{x:.0},{y:.0} {}", path(element));
        if let Some(role) = element.role() {
            let _ = write!(text, " {role:?}");
        }
        for (name, value) in [("label", element.label()), ("value", element.value())] {
            if let Some(value) = value {
                let _ = write!(text, " {name}={value:?}");
            }
        }
        for (name, on) in [("disabled", element.disabled()), ("selected", element.selected())] {
            if on == Some(true) {
                let _ = write!(text, " {name}");
            }
        }
        text.push('\n');
    }
    text
}

fn texts(window: &Window, words: &str) -> String {
    let mut lines = String::new();
    for text in gpui_kit::base::test_support::texts(window) {
        if text.visible() && text.text().contains(words) {
            let bounds = text.bounds();
            let _ =
                writeln!(lines, "{:.0},{:.0} {}", bounds.center().x.as_f32(), bounds.center().y.as_f32(), text.text());
        }
    }
    lines
}
