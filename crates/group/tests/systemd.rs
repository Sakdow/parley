//! With the systemd of the user. A computer without it has nothing to test.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use group::{Group, Groups};
use protocol::{Heavy, MemoryLimit, MemoryStop};
use std::{
    io::{Read as _, Write as _},
    os::unix::process::ExitStatusExt as _,
    process::{Child, Command, Stdio},
    sync::mpsc::channel,
    time::{Duration, Instant},
};

const LONG: Duration = Duration::from_secs(20);
/// Longer than the wait of the watcher after a change.
const LATE: Duration = Duration::from_millis(600);

struct Desk(Groups);

impl Desk {
    fn new(name: &str) -> Option<Self> {
        let groups = Groups::new(name);
        if groups.folder().is_none() {
            println!("this system makes no group of memory, so there is nothing to test");
            return None;
        }
        Some(Self(groups))
    }

    fn start(&self, script: &str) -> (Child, Group) {
        let group = self.0.open(Heavy::App, "claude.memory", MemoryLimit::Megabytes(64)).unwrap();
        let (program, rest) = group.prefix().split_first().unwrap();
        let mut command = Command::new(program);
        command.args(rest).args(["sh", "-c", script]).stdin(Stdio::piped()).stdout(Stdio::piped());
        (command.spawn().unwrap(), group)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[test]
fn a_program_in_a_group_is_the_same_as_without() {
    let Some(desk) = Desk::new("idetestsame") else { return };
    let start = Instant::now();
    let (mut child, group) = desk.start("read word; echo $word $$; exit 7");
    child.stdin.take().unwrap().write_all(b"hello\n").unwrap();
    let mut text = String::new();
    child.stdout.take().unwrap().read_to_string(&mut text).unwrap();
    assert_eq!(text, format!("hello {}\n", child.id()), "the pid is the one of the program");
    assert_eq!(child.wait().unwrap().code(), Some(7));
    println!("a start in a group and its end take {:?}", start.elapsed());
    assert_eq!(group.ended(false), None);

    let (mut child, group) = desk.start("sleep 30");
    child.kill().unwrap();
    assert_eq!(child.wait().unwrap().signal(), Some(9));
    assert_eq!(group.ended(true).unwrap().limit_mb, None, "no group was full");
}

#[test]
fn a_full_group_loses_its_largest_process() {
    let Some(desk) = Desk::new("idetestfull") else { return };
    let (tell, told) = channel::<MemoryStop>();
    desk.0.watch(move |stop| drop(tell.send(stop)));
    let hungry = "head -c 300000000 /dev/zero | tail -c 300000000 >/dev/null";
    let (mut child, group) = desk.start(&format!("{hungry}; read word"));
    let stop = told.recv_timeout(LONG).unwrap();
    assert_eq!((stop.whole, stop.limit_mb), (false, Some(64)));
    drop(child.stdin.take());
    child.wait().unwrap();
    assert_eq!(group.ended(false), None);

    let (mut child, group) = desk.start("sleep 3 & x=$(head -c 300000000 /dev/zero | tr '\\000' a); echo $x");
    let status = child.wait().unwrap();
    // The sleep keeps the group after the end of the program, as a slow computer does. The watcher looks first.
    std::thread::sleep(LATE);
    let stop = group.ended(status.signal() == Some(9)).unwrap();
    let events = std::fs::read_to_string(desk.0.folder().unwrap().join("memory.events")).unwrap_or_default();
    assert_eq!((stop.whole, stop.limit_mb), (true, Some(64)), "the counts of the parent:\n{events}");
    assert_eq!(told.recv_timeout(LONG).unwrap(), stop);
}
