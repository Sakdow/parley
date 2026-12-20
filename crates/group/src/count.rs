//! Which group lost a process. The kernel counts it in the group and in its parent. The file of a group goes away with its
//! last process, so what only the parent counted belongs to a group that is gone.

use protocol::{Heavy, MemoryStop};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::Duration,
};

pub const EVENTS: &str = "memory.events";
/// The processes of a group, one pid a line.
const PROCS: &str = "cgroup.procs";
/// The processes that the kernel stopped.
const KILLS: &str = "oom_kill";
/// The times that a group needed more than its limit.
const FULL: &str = "oom";
/// The flag of `/proc/<pid>/stat` for a process that already exits.
const PF_EXITING: u32 = 0x4;
/// Signal 9 in the masks of `/proc/<pid>/status`.
const SIGKILL_BIT: u64 = 1 << 8;
/// Longer than the step between the kill that a process takes and its flag of exit.
const RECHECK: Duration = Duration::from_millis(50);

#[derive(Default)]
pub struct Counts {
    last: u64,
    /// The ends that have an owner.
    owned: u64,
    /// The times that a group was full and that explain an end.
    full: u64,
    live: BTreeMap<u64, Live>,
}

struct Live {
    folder: PathBuf,
    stop: MemoryStop,
    seen: u64,
    /// The ends that nobody told yet.
    fresh: u64,
}

impl Counts {
    pub fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    pub fn add(&mut self, key: u64, folder: PathBuf, stop: MemoryStop) {
        self.live.insert(key, Live { folder, stop, seen: 0, fresh: 0 });
    }

    pub fn remove(&mut self, key: u64) {
        self.live.remove(&key);
    }

    /// The folder, the program and the limit of each group.
    pub fn live(&self) -> Vec<(PathBuf, Heavy, Option<u32>)> {
        self.live.values().map(|live| (live.folder.clone(), live.stop.program.clone(), live.stop.limit_mb)).collect()
    }

    /// Gives the new ends to the groups that still exist. The answer is the number of the ends without an owner.
    fn share(&mut self, parent: &Path) -> u64 {
        // The parent is first, so an end that comes now never counts as the end of another group.
        let total = read(parent, KILLS).unwrap_or(0);
        for live in self.live.values_mut() {
            let kills = read(&live.folder, KILLS).unwrap_or(live.seen);
            let new = kills.saturating_sub(live.seen);
            live.seen = kills;
            live.fresh += new;
            self.owned += new;
        }
        total.saturating_sub(self.owned)
    }

    /// The kernel also counts the ends that it made because the whole computer was full. Then no group reached its limit.
    fn cause(&mut self, parent: &Path, stop: MemoryStop) -> MemoryStop {
        let full = read(parent, FULL).unwrap_or(0);
        let limited = std::mem::replace(&mut self.full, full) < full;
        MemoryStop { limit_mb: stop.limit_mb.filter(|_| limited), ..stop }
    }

    /// The groups that lost a process since the last look and that continue.
    pub fn look(&mut self, parent: &Path) -> Vec<MemoryStop> {
        let rest = self.share(parent);
        if self.live.values().all(|live| live.folder.exists()) {
            self.owned += rest;
        }
        let lost = self.live.values_mut().filter(|live| live.fresh > 0 && !program_ended(&live.folder));
        let lost = lost.map(|live| {
            live.fresh = 0;
            live.stop.clone()
        });
        let lost: Vec<MemoryStop> = lost.collect();
        lost.into_iter().map(|stop| self.cause(parent, stop)).collect()
    }

    pub fn ended(&mut self, key: u64, parent: &Path, killed: bool) -> Option<MemoryStop> {
        let rest = self.share(parent);
        let live = self.live.remove(&key).filter(|_| killed)?;
        let stop = MemoryStop { whole: true, ..live.stop };
        if live.fresh > 0 {
            return Some(self.cause(parent, stop));
        }
        if rest > 0 {
            self.owned += 1;
            return Some(self.cause(parent, stop));
        }
        Some(MemoryStop { limit_mb: None, ..stop })
    }
}

/// The kernel counts a kill before the program ends. A kill that ended the program waits for [`Counts::ended`], which
/// tells it once, with the whole program. The program is the process that this engine started. A look can fall between
/// two steps of the exit, so a program that seems to live gets a second look.
fn program_ended(folder: &Path) -> bool {
    program_gone(folder) || {
        std::thread::sleep(RECHECK);
        program_gone(folder)
    }
}

fn program_gone(folder: &Path) -> bool {
    let Ok(procs) = std::fs::read_to_string(folder.join(PROCS)) else { return false };
    let engine = std::process::id();
    !procs.lines().any(|pid| is_program(pid.trim(), engine))
}

/// A process that the engine started and that the kernel does not end. The kernel sends its kill before it counts
/// it, and a large process takes time to give its memory back, so a killed program still has its parent for a while.
fn is_program(pid: &str, engine: u32) -> bool {
    // The process takes its kill out of the pending signals, then sets its flag of exit. In this order, one read sees one.
    if has_kill(pid) {
        return false;
    }
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let fields: Vec<&str> = stat.rsplit_once(')').map_or("", |(_, rest)| rest).split_whitespace().collect();
    let number = |at: usize| fields.get(at).and_then(|field| field.parse::<u32>().ok());
    let (state, parent, flags) = (fields.first().copied(), number(1), number(6));
    let exits = state == Some("Z") || flags.is_some_and(|flags| flags & PF_EXITING != 0);
    parent == Some(engine) && !exits
}

/// A `SIGKILL` waits for the process.
fn has_kill(pid: &str) -> bool {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let masks = status.lines().filter_map(|line| line.strip_prefix("SigPnd:").or_else(|| line.strip_prefix("ShdPnd:")));
    masks.filter_map(|mask| u64::from_str_radix(mask.trim(), 16).ok()).any(|mask| mask & SIGKILL_BIT != 0)
}

/// A count of the kernel for this group and what is below it.
fn read(folder: &Path, name: &str) -> Option<u64> {
    let text = std::fs::read_to_string(folder.join(EVENTS)).ok()?;
    text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))?.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree {
        parent: tempfile::TempDir,
        counts: Counts,
    }

    impl Tree {
        fn new(groups: &[&str]) -> Self {
            let mut tree = Self { parent: tempfile::tempdir().unwrap(), counts: Counts::default() };
            tree.write("", 0);
            for name in groups {
                let folder = tree.parent.path().join(name);
                std::fs::create_dir(&folder).unwrap();
                let program = Heavy::Thread { thread: (*name).into() };
                let stop = MemoryStop { program, limit_mb: Some(256), setting: "claude.memory".into(), whole: false };
                let key = tree.counts.next();
                tree.counts.add(key, folder, stop);
                tree.write(name, 0);
            }
            tree
        }

        fn write(&self, name: &str, kills: u64) {
            self.write_all(name, kills, kills);
        }

        fn write_all(&self, name: &str, full: u64, kills: u64) {
            let text = format!("low 0\noom {full}\noom_kill {kills}\noom_group_kill 0\n");
            std::fs::write(self.parent.path().join(name).join(EVENTS), text).unwrap();
        }

        fn gone(&self, name: &str) {
            std::fs::remove_dir_all(self.parent.path().join(name)).unwrap();
        }

        fn look(&mut self) -> Vec<String> {
            let name = |stop: MemoryStop| match stop.program {
                Heavy::Thread { thread } if !stop.whole => thread.to_string(),
                _ => panic!("a command of a thread ended"),
            };
            self.counts.look(self.parent.path()).into_iter().map(name).collect()
        }

        /// `Some(true)` if the limit stopped the program, `Some(false)` if the system did.
        fn ended(&mut self, key: u64, killed: bool) -> Option<bool> {
            self.counts.ended(key, self.parent.path(), killed).map(|stop| stop.limit_mb.is_some())
        }
    }

    #[test]
    fn a_command_that_ends_is_told_once() {
        let mut tree = Tree::new(&["a", "b"]);
        assert!(tree.look().is_empty());
        tree.write("", 1);
        tree.write("b", 1);
        assert_eq!(tree.look(), ["b"]);
        assert!(tree.look().is_empty());
        assert_eq!(tree.ended(2, false), None, "a normal end has no cause in the memory");
    }

    #[test]
    fn the_parent_remembers_a_group_that_is_gone() {
        let mut tree = Tree::new(&["a", "b"]);
        tree.write("", 1);
        tree.gone("a");
        assert!(tree.look().is_empty());
        assert_eq!(tree.ended(1, true), Some(true));
        assert_eq!(tree.ended(2, true), Some(false), "the end of the first group has one owner");
    }

    #[test]
    fn an_end_without_an_owner_does_not_blame_the_next_group() {
        let mut tree = Tree::new(&["a", "b"]);
        tree.write("", 1);
        tree.gone("a");
        assert_eq!(tree.ended(1, false), None);
        assert!(tree.look().is_empty());
        assert_eq!(tree.ended(2, true), Some(false));
    }

    #[test]
    fn a_computer_that_is_full_is_not_the_limit_of_a_group() {
        let mut tree = Tree::new(&["a"]);
        tree.write_all("", 0, 1);
        tree.write_all("a", 0, 1);
        assert_eq!(tree.ended(1, true), Some(false));
    }

    #[test]
    fn a_program_that_ends_before_its_children_has_its_cause() {
        let mut tree = Tree::new(&["a"]);
        tree.write("", 1);
        tree.write("a", 1);
        assert_eq!(tree.ended(1, true), Some(true));
        assert!(tree.look().is_empty(), "the end of the program says it already");
    }

    #[test]
    fn a_kill_that_ends_the_program_is_told_with_its_end() {
        let mut tree = Tree::new(&["a"]);
        std::fs::write(tree.parent.path().join("a").join(PROCS), "").unwrap();
        tree.write("", 1);
        tree.write("a", 1);
        assert!(tree.look().is_empty(), "the group has no program left");
        assert_eq!(tree.ended(1, true), Some(true));
    }

    #[test]
    fn a_kill_beside_the_program_is_told_at_once() {
        let mut tree = Tree::new(&["a"]);
        let mut program = std::process::Command::new("sleep").arg("10").spawn().unwrap();
        std::fs::write(tree.parent.path().join("a").join(PROCS), format!("{}\n", program.id())).unwrap();
        tree.write("", 1);
        tree.write("a", 1);
        assert_eq!(tree.look(), ["a"]);
        program.kill().unwrap();
        program.wait().unwrap();
    }
}
