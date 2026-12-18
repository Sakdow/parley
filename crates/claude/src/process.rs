//! The end of a process and of all that it started.
//!
//! Claude Code runs each command in a process group of its own. A `SIGKILL` on the group of `claude` leaves them alive,
//! and `SIGTERM` lets `claude` end them. So `SIGTERM` comes first, and `SIGKILL` goes to each descendant.

use rustix::process::{Pid, Signal, kill_process, kill_process_group};
use std::collections::{HashMap, HashSet};

pub(crate) fn interrupt(pid: u32) {
    signal(pid, Signal::INT);
}

pub(crate) fn terminate_group(pid: u32) {
    if let Some(pid) = raw(pid) {
        let _ = kill_process_group(pid, Signal::TERM);
    }
}

/// Runs `ps`, so it can take some milliseconds.
pub(crate) fn kill_tree(pid: u32) {
    let below = descendants(pid);
    if let Some(pid) = raw(pid) {
        let _ = kill_process_group(pid, Signal::KILL);
    }
    for pid in below {
        signal(pid, Signal::KILL);
    }
}

fn signal(pid: u32, signal: Signal) {
    if let Some(pid) = raw(pid) {
        let _ = kill_process(pid, signal);
    }
}

fn raw(pid: u32) -> Option<Pid> {
    i32::try_from(pid).ok().filter(|pid| *pid > 1).and_then(Pid::from_raw)
}

fn descendants(pid: u32) -> HashSet<u32> {
    match std::process::Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output() {
        Ok(listed) => below(pid, &String::from_utf8_lossy(&listed.stdout)),
        Err(error) => {
            tracing::warn!(%error, "ps does not run, so a command of Claude can stay alive");
            HashSet::new()
        }
    }
}

fn below(root: u32, listing: &str) -> HashSet<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for line in listing.lines() {
        let mut numbers = line.split_whitespace().map_while(|n| n.parse::<u32>().ok());
        if let (Some(pid), Some(parent)) = (numbers.next(), numbers.next()) {
            children.entry(parent).or_default().push(pid);
        }
    }
    let (mut found, mut next) = (HashSet::new(), vec![root]);
    while let Some(pid) = next.pop() {
        for child in children.remove(&pid).unwrap_or_default() {
            found.insert(child);
            next.push(child);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_descendants_are_the_children_of_the_children() {
        let listing = "  1 0\n 10 1\n 11 10\n 12 11\n 13 1\nbad line\n 14 12\n";
        assert_eq!(below(10, listing), HashSet::from([11, 12, 14]));
        assert!(below(13, listing).is_empty());
    }

    #[test]
    fn a_signal_never_goes_to_everyone() {
        assert!(raw(0).is_none() && raw(1).is_none() && raw(u32::MAX).is_none());
    }
}
