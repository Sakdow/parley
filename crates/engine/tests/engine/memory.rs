//! A program that fills its memory stops alone. The limits are small and the programs are false.

use crate::app::{App, Window, until};
use fake_claude::{Scenario, Turn as Plays};
use group::Groups;
use protocol::{wire::ToEngine, *};
use std::{path::PathBuf, sync::OnceLock};

/// `tail` keeps all that it reads until the end of the input.
const HUNGRY: &str = "head -c 700000000 /dev/zero | tail -c 700000000 | wc -c";
const LIMIT: MemoryLimit = MemoryLimit::Megabytes(256);

/// The folder of the slices of the user. `None` if this system makes no group.
fn slices() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    let find = || {
        let groups = Groups::new("idetest");
        let folder = groups.folder().and_then(|folder| folder.ancestors().nth(2)).map(PathBuf::from);
        groups.close();
        folder
    };
    let found = FOUND.get_or_init(find).clone();
    if found.is_none() {
        println!("this system makes no group of memory, so there is nothing to test");
    }
    found
}

fn limit(window: &mut Window) {
    let mut settings = window.replica.settings.clone();
    (settings.claude.memory, settings.code.program_memory) = (LIMIT, LIMIT);
    window.command(Command::UpdateSettings(settings.into())).unwrap();
}

fn stop(window: &mut Window, program: &Heavy) -> MemoryStop {
    window.until("the news about the memory", |window| {
        window.live.iter().find_map(|live| match live {
            Live::MemoryFull(stop) if stop.program == *program => Some(stop.clone()),
            _ => None,
        })
    })
}

#[test]
fn a_command_that_fills_the_memory_ends_and_claude_continues() {
    if slices().is_none() {
        return;
    }
    let app = App::new(Scenario::new().turn(Plays::new().run(HUNGRY).say("It used too much.")));
    let mut window = app.window();
    limit(&mut window);
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    let ended = window.end(&thread, &turn);
    assert_eq!((ended.state, ended.failure), (TurnState::Done, None));
    assert_eq!(window.story(&thread, &turn).last().unwrap(), "say It used too much.");
    let stop = stop(&mut window, &Heavy::Thread { thread });
    assert_eq!((stop.whole, stop.limit_mb, stop.setting.as_str()), (false, Some(256), "claude.memory"));
}

#[test]
fn a_claude_that_fills_the_memory_stops_alone_and_says_why() {
    let Some(slices) = slices() else { return };
    let mut app = App::new(
        Scenario::new()
            .turn(Plays::on("Fill").say("I start.").fill(700))
            .turn(Plays::on("Other").say("I work.").hang())
            .turn(Plays::on("Again").say("Back.")),
    );
    let mut window = app.window();
    limit(&mut window);
    let workspace = window.workspace("Work", &[]);
    let (hungry, other) = (window.thread(&workspace, Vec::new()), window.thread(&workspace, Vec::new()));
    let calm = window.send(&other, "Other");
    window.until("the other thread", |window| (!window.story(&other, &calm).is_empty()).then_some(()));
    let turn = window.send(&hungry, "Fill");
    let ended = window.end(&hungry, &turn);

    let program = Heavy::Thread { thread: hungry.clone() };
    let expected = MemoryStop { program, limit_mb: Some(256), setting: "claude.memory".into(), whole: true };
    assert_eq!(ended.failure, Some(TurnFailure::Memory(expected.clone())), "{:?}", ended.state);
    let TurnState::Failed { reason } = &ended.state else { panic!("{:?}", ended.state) };
    assert!(reason.contains("more than 256 MB") && reason.contains("`claude.memory`"), "{reason}");
    assert_eq!(stop(&mut window, &expected.program), expected);
    window.until("the error", |window| {
        window.replica.faults.values().any(|fault| fault.last.code == "memory.full").then_some(())
    });

    let turn = window.send(&hungry, "Again");
    assert_eq!(window.end(&hungry, &turn).state, TurnState::Done, "the next message starts Claude again");
    assert_eq!(window.turn(&other, &calm).unwrap().state, TurnState::Running, "the other thread saw nothing");

    let slice = slices.join(format!("{0}.slice/{0}-{1}.slice", link::FOLDER, app.pid()));
    assert!(slice.exists());
    window.command(Command::Stop { thread: other.clone() }).unwrap();
    window.end(&other, &calm);
    assert!(app.engine().arg("stop").output().unwrap().status.success());
    assert!(app.ends());
    until("the end of the groups", || (!slice.exists()).then_some(()));
}

#[test]
fn a_command_of_a_terminal_ends_and_the_shell_continues() {
    if slices().is_none() {
        return;
    }
    let app = App::new(Scenario::new());
    let folder = app.repo("nodes", &[("a.txt", "1\n")]);
    let mut window = app.window();
    limit(&mut window);
    window.workspace("Work", &[&folder]);
    let (terminal, repo) = (TerminalId::new(), window.repo("nodes"));
    window.command(Command::OpenTerminal { terminal: terminal.clone(), repo, cols: 80, rows: 10 }).unwrap();
    let type_line = |window: &mut Window, text: &str| {
        let bytes = format!("{text}\r").into_bytes();
        window.command(Command::TypeTerminal { terminal: terminal.clone(), bytes }).unwrap();
    };
    let program = Heavy::Terminal { terminal: terminal.clone() };
    type_line(&mut window, HUNGRY);
    let first = stop(&mut window, &program);
    assert_eq!((first.whole, first.setting.as_str()), (false, "code.program_memory"));

    window.live.clear();
    type_line(&mut window, "exec tail -c 700000000 < <(head -c 700000000 /dev/zero)");
    assert!(stop(&mut window, &program).whole, "the program of the terminal itself ended");
    window.until("the end of the terminal", |window| {
        let is = |live: &Live| matches!(live, Live::TerminalClosed { terminal: t, .. } if *t == terminal);
        window.live.iter().any(is).then_some(())
    });
}

#[test]
fn the_memory_counts_the_engine_the_windows_and_each_program() {
    let app = App::new(Scenario::new().turn(Plays::new().say("Here.")));
    let mut window = app.window();
    let measured = ProcessMemory {
        kinds: vec![(MemoryKind::Data, 300 << 20), (MemoryKind::Graphics, 20 << 20)],
        peak_bytes: 400 << 20,
    };
    window.tell(ToEngine::Memory { memory: measured.clone() });
    let workspace = window.workspace("Work", &[]);
    let thread = window.thread(&workspace, Vec::new());
    let turn = window.send(&thread, "Go");
    window.end(&thread, &turn);

    let report = until("the memory of the windows", || {
        let Ok(Reply::Memory(report)) = window.ask(Query::Memory) else { panic!("no memory") };
        report.window.is_some().then_some(report)
    });
    assert_eq!(report.window, Some(measured), "one window gives its own numbers");
    assert!(report.engine.bytes() > 0 && report.engine.peak_bytes >= report.engine.bytes());
    assert!(report.computer_bytes > report.engine.bytes());
    if slices().is_some() {
        let claude = report.programs.iter().find(|program| program.program == Heavy::Thread { thread: thread.clone() });
        assert!(
            claude.is_some_and(|claude| claude.bytes > 0),
            "the group of Claude counts its memory: {:?}",
            report.programs
        );
    }
}
