use rustix::io;
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process, waitid};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// A process that ignores the hangup signal has this time to end.
const GRACE: Duration = Duration::from_millis(300);
const LIMIT: Duration = Duration::from_secs(1);

/// How the leader of the session ended, without the collection of its state. As long as nobody collects it, the kernel
/// gives its number to no other process.
pub(crate) fn exit_code(leader: Pid) -> Option<Option<i32>> {
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    match waitid(WaitId::Pid(leader), options) {
        Ok(status) => status.map(|status| status.exit_status()),
        Err(io::Errno::INTR) => None,
        Err(_) => Some(None),
    }
}

/// Another process sent `SIGKILL` to the leader, which ended.
pub(crate) fn is_killed(leader: Pid) -> bool {
    let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    let ended = waitid(WaitId::Pid(leader), options).ok().flatten();
    ended.is_some_and(|status| status.terminating_signal() == Some(Signal::KILL.as_raw()))
}

/// Stops all the processes of the session: the shell, its jobs and their children.
pub(crate) fn end(leader: Pid) {
    let start = Instant::now();
    let mut told = HashSet::new();
    loop {
        let members: Vec<Pid> =
            members(leader).into_iter().filter(|pid| *pid != leader || exit_code(leader).is_none()).collect();
        if members.is_empty() {
            return;
        }
        let age = start.elapsed();
        if age > LIMIT {
            tracing::warn!(count = members.len(), "Some processes of a terminal did not stop.");
            return;
        }
        for pid in members {
            if age > GRACE {
                let _ = kill_process(pid, Signal::KILL);
            } else if told.insert(pid) {
                let _ = kill_process(pid, Signal::HUP);
                // A stopped job receives the hangup only when it continues.
                let _ = kill_process(pid, Signal::CONT);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// `getsid` gives 0 for a kernel thread, which `rustix` refuses with a panic.
#[cfg(target_os = "linux")]
fn members(leader: Pid) -> Vec<Pid> {
    let Ok(entries) = std::fs::read_dir("/proc") else { return Vec::new() };
    let numbers = entries.flatten().filter_map(|entry| entry.file_name().to_str()?.parse().ok());
    let session = |pid: &i32| session_of(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?);
    numbers.filter(|pid| session(pid) == Some(leader.as_raw_pid())).filter_map(Pid::from_raw).collect()
}

/// The session of a living process. The name of the program can contain spaces and parentheses.
#[cfg(target_os = "linux")]
fn session_of(stat: &str) -> Option<i32> {
    let mut fields = stat.rsplit_once(") ")?.1.split(' ');
    if matches!(fields.next()?, "Z" | "X") {
        return None;
    }
    fields.nth(2)?.parse().ok()
}

#[cfg(not(target_os = "linux"))]
fn members(leader: Pid) -> Vec<Pid> {
    let Ok(output) = std::process::Command::new("ps").args(["-A", "-o", "pid="]).output() else { return Vec::new() };
    let text = String::from_utf8_lossy(&output.stdout);
    let pids = text.split_whitespace().filter_map(|pid| Pid::from_raw(pid.parse().ok()?));
    pids.filter(|pid| rustix::process::getsid(Some(*pid)) == Ok(leader)).collect()
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn session_of_a_process() {
        assert_eq!(session_of("12 (a) b) (c) S 1 11 10 34816 12"), Some(10));
        assert_eq!(session_of("12 (sh) Z 1 11 10 0 -1"), None);
        assert_eq!(session_of(""), None);
    }

    #[test]
    fn this_process_is_in_its_session() {
        let session = rustix::process::getsid(None).unwrap();
        assert!(members(session).contains(&rustix::process::getpid()));
    }
}
