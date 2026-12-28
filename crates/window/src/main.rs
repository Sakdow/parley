//! The program of the windows.
//!
//! - no argument: the app, with its engine.
//! - `--demo`: the app with the false engine, so nothing on the computer changes.
//! - `--startup <runs>`: opens the app many times and prints the time of each step until its first page.
//! - `--shot <screen> <file> [--light] [--small]`: draws one screen in a file, without a display. `--small` gives the
//!   smallest size of a window. Needs the `stage` feature.
//! - `--pilot <socket>`: the app with its engine and without a display. Needs the `stage` feature.
//! - `--tell <socket> <command>…`: sends commands to this app. Needs the `stage` feature.

#[cfg(all(feature = "stage", unix))]
mod pilot;

use anyhow::{Context as _, Result};
use gpui_kit::{App, QuitMode};
use jiff::tz::TimeZone;
use std::path::PathBuf;
use ui::{Assets, Edition, Look};
use window::{
    client::{Ask as _, Client},
    link, open_window, screens,
    startup::{self, Step},
};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    startup::begin(args.first().is_some_and(|arg| arg == startup::ONCE));
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [] | [startup::ONCE] => run(false),
        ["--startup", runs] => {
            let table = startup::measure(runs.parse().context("the number of runs")?)?;
            // rules: allow(print) a command of the terminal gives its result there
            print!("{table}");
            Ok(())
        }
        ["--demo"] => run(true),
        #[cfg(feature = "stage")]
        ["--shot", name, file, options @ ..] => shot(name, file.into(), options),
        #[cfg(all(feature = "stage", unix))]
        ["--pilot", socket] => pilot::run(socket.as_ref(), ::link::state_folder(), engine_program()?),
        #[cfg(all(feature = "stage", unix))]
        ["--tell", socket, commands @ ..] => pilot::tell(socket.as_ref(), commands),
        _ => anyhow::bail!("unknown arguments. Use --demo, or --shot <screen> <file> [--light] [--small]"),
    }
}

fn run(demo: bool) -> Result<()> {
    // The folders move before a part of the app opens a file in them.
    let taken = ::link::take_folders();
    let folder = ::link::state_folder();
    let (fault, faults) = async_channel::unbounded();
    let _trace = trace::start(trace::Options {
        process: protocol::Process::Window,
        build: ::link::BUILD.into(),
        folder: folder.clone(),
        faults: Box::new(move |report| drop(fault.try_send(report))),
    })?;
    ::link::log_taken(taken);
    if !demo && ::link::window_starts() {
        window::open_new(None);
        return Ok(());
    }
    startup::mark(Step::Traces);
    let engine = engine_program()?;
    let app = gpui_kit::application().with_assets(Assets).with_quit_mode(QuitMode::LastWindowClosed);
    app.run(move |cx: &mut App| {
        startup::mark(Step::Display);
        if let Err(error) = start(demo, folder, engine, cx) {
            tracing::error!(code = "window.start", %error, "The app did not start");
            return cx.quit();
        }
        // The engine keeps the faults of all the processes, so the maintainer session sees one list.
        // A refused report stays quiet: as a fault of its own it would come back here without end.
        cx.spawn(async move |cx| {
            while let Ok(report) = faults.recv().await {
                cx.update(|cx| cx.attempt(protocol::Command::ReportFault(report)).detach());
            }
        })
        .detach();
    });
    Ok(())
}

fn start(demo: bool, folder: PathBuf, engine: PathBuf, cx: &mut App) -> Result<()> {
    ui::init(Look::default(), cx)?;
    if ::link::dev_build() && !demo {
        cx.set_global(Edition::Dev);
    }
    startup::mark(Step::Design);
    if demo {
        screens::install_demo(cx);
    } else {
        cx.set_global(window::Pastes(folder.join("pastes")));
        cx.set_global(ui::SystemClipboard::default());
        let link = link::engine(folder, engine, cx);
        Client::install(link, None, TimeZone::system(), cx);
        window::bind_keys(cx);
        window::memory::follow(cx);
    }
    window::warm::follow(cx);
    open_window(None, None, cx);
    cx.activate(true);
    Ok(())
}

/// The engine is beside the program of the windows.
fn engine_program() -> Result<PathBuf> {
    let here = std::env::current_exe().context("cannot find the program of the app")?;
    Ok(here.with_file_name(if cfg!(windows) { "engine.exe" } else { "engine" }))
}

#[cfg(feature = "stage")]
fn shot(name: &str, file: PathBuf, options: &[&str]) -> Result<()> {
    if let Some(unknown) = options.iter().find(|option| !matches!(**option, "--light" | "--small")) {
        anyhow::bail!("unknown option {unknown}. Use --light or --small");
    }
    let dark = !options.contains(&"--light");
    let size = if options.contains(&"--small") {
        (f32::from(window::MIN_SIZE.width), f32::from(window::MIN_SIZE.height))
    } else {
        stage::SIZE
    };
    let screens = screens::all();
    let screen = screens.iter().find(|screen| screen.name == name).with_context(|| {
        let names: Vec<_> = screens.iter().map(|screen| screen.name).collect();
        format!("no screen has the name {name}. The names are {}", names.join(", "))
    })?;
    screen.open_at(Look { dark, ..Look::default() }, size)?.save(&file)?;
    // rules: allow(print) a command of the terminal gives its result there
    println!("{}", file.display());
    Ok(())
}
