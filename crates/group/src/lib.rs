//! Groups of processes with a limit of memory. A program that fills the memory stops alone, and not the app.
//!
//! On Linux, systemd makes the group. [`Group::prefix`] goes in front of the command: `systemd-run` enters the group,
//! then becomes the program. So the pid, the pipes, the terminal, the signals and the exit code are the ones of the
//! program. A start takes about 8 ms more. Elsewhere, [`Groups::open`] gives nothing and the program starts alone.
//!
//! The kernel stops the largest process of a full group. It is often a command, and the program that started it
//! continues. [`Group::ended`] tells why the program itself stopped. [`Groups::watch`] tells the two cases.

mod count;
mod systemd;

use count::Counts;
use protocol::{Heavy, MemoryLimit, MemoryStop, ProgramMemory};
use rustix::event::{PollFd, PollFlags, poll};
use std::{
    fs::File,
    io::{Read as _, Seek as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};
use systemd::Systemd;

const MEGABYTE: u64 = 1024 * 1024;
/// A program that ends tells it itself, so the news about its group waits for it.
const SETTLE: Duration = Duration::from_millis(200);

/// The groups of one engine. A clone shares them.
#[derive(Clone)]
pub struct Groups(Arc<Inner>);

struct Inner {
    name: String,
    systemd: OnceLock<Option<Systemd>>,
    counts: Mutex<Counts>,
    on_stop: OnceLock<Box<dyn Fn(MemoryStop) + Send + Sync>>,
}

impl Inner {
    fn counts(&self) -> MutexGuard<'_, Counts> {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn tell(&self, stop: MemoryStop) {
        if let Some(on_stop) = self.on_stop.get() {
            on_stop(stop);
        }
    }
}

impl Groups {
    /// `name` starts the names of the units, such as `app` in `app-42-claude-th_1-3.scope`.
    pub fn new(name: &str) -> Self {
        let (systemd, on_stop) = (OnceLock::new(), OnceLock::new());
        Self(Arc::new(Inner { name: name.into(), systemd, counts: Mutex::default(), on_stop }))
    }

    /// Looks for systemd at the first call, which takes some milliseconds.
    fn systemd(&self) -> Option<&Systemd> {
        let find = || {
            let found = Systemd::find(&self.0.name);
            tracing::info!(found = found.is_some(), "groups of memory");
            found
        };
        self.0.systemd.get_or_init(find).as_ref()
    }

    /// The folder where the kernel counts what happens in all the groups. `None` if the system makes no group.
    pub fn folder(&self) -> Option<&Path> {
        self.systemd().map(|systemd| systemd.folder.as_path())
    }

    /// A group for one start of a program. `None` if the program starts alone.
    pub fn open(&self, program: Heavy, setting: &str, limit: MemoryLimit) -> Option<Group> {
        let total = || trace::memory::computer().unwrap_or(0) / MEGABYTE;
        let megabytes = match limit {
            MemoryLimit::None => return None,
            MemoryLimit::Megabytes(megabytes) => u64::from(megabytes),
            MemoryLimit::Percent(percent) => total() * u64::from(percent) / 100,
        };
        let systemd = self.systemd().filter(|_| megabytes > 0)?;
        let label = label(&program);
        let limit_mb = Some(megabytes.min(u32::MAX.into()) as u32);
        let stop = MemoryStop { program, limit_mb, setting: setting.into(), whole: false };
        let mut counts = self.0.counts();
        let key = counts.next();
        let unit = format!("{}-{}-{label}-{key}.scope", self.0.name, std::process::id());
        counts.add(key, systemd.folder.join(&unit), stop);
        let prefix = systemd.prefix(&unit, megabytes * MEGABYTE);
        Some(Group { inner: self.0.clone(), key, prefix })
    }

    /// Calls `on` each time that the memory ends a program, or a command of a program that continues.
    pub fn watch(&self, on: impl Fn(MemoryStop) + Send + Sync + 'static) {
        let _ = self.0.on_stop.set(Box::new(on));
        let groups = self.clone();
        let work = move || {
            let Some(folder) = groups.folder() else { return };
            let Ok(mut events) = File::open(folder.join(count::EVENTS)) else { return };
            while changed(&mut events) {
                std::thread::sleep(SETTLE);
                let stops = groups.0.counts().look(folder);
                stops.into_iter().for_each(|stop| groups.0.tell(stop));
            }
        };
        if let Err(error) = std::thread::Builder::new().name("memory".into()).spawn(work) {
            tracing::warn!(%error, "nobody watches the memory of the programs");
        }
    }

    /// The memory of each program that runs in a group. The kernel counts it with all the commands of the program.
    pub fn usage(&self) -> Vec<ProgramMemory> {
        let live = self.0.counts().live();
        let usage = live.into_iter().filter_map(|(folder, program, limit_mb)| {
            let bytes = value(&folder, "memory.current")?;
            let peak_bytes = value(&folder, "memory.peak").unwrap_or(bytes);
            Some(ProgramMemory { program, bytes, peak_bytes, limit_bytes: limit_mb.map(|mb| u64::from(mb) * MEGABYTE) })
        });
        usage.collect()
    }

    /// Ends all that is still in a group. It blocks for a second at most.
    pub fn close(&self) {
        if let Some(Some(systemd)) = self.0.systemd.get() {
            systemd.stop();
        }
    }
}

/// Waits for a change of the file. `false` if the group is gone.
fn changed(events: &mut File) -> bool {
    let mut text = String::new();
    if events.rewind().and_then(|()| events.read_to_string(&mut text)).is_err() {
        return false;
    }
    loop {
        match poll(&mut [PollFd::new(events, PollFlags::PRI)], None) {
            Ok(_) => return true,
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return false,
        }
    }
}

/// The place of one program. It exists as long as the program runs.
pub struct Group {
    inner: Arc<Inner>,
    key: u64,
    prefix: Vec<String>,
}

impl Group {
    /// The words to put in front of the program and of its arguments.
    pub fn prefix(&self) -> &[String] {
        &self.prefix
    }

    /// Why the program stopped. `killed` means that a `SIGKILL` which the app did not send ended it. Call it as soon as
    /// the program ends.
    pub fn ended(&self, killed: bool) -> Option<MemoryStop> {
        let folder = self.inner.systemd.get()?.as_ref()?.folder.clone();
        let stop = self.inner.counts().ended(self.key, &folder, killed);
        stop.inspect(|stop| self.inner.tell(stop.clone()))
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.inner.counts().remove(self.key);
    }
}

impl std::fmt::Debug for Group {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Group").field("key", &self.key).finish_non_exhaustive()
    }
}

/// Finds a program like a shell does. A start in a group gives no error for a program that does not exist.
pub fn find(program: &str, path: Option<&str>) -> Option<PathBuf> {
    if program.contains('/') {
        return Some(PathBuf::from(program)).filter(|file| file.is_file());
    }
    let path = path.map(Into::into).or_else(|| std::env::var_os("PATH"))?;
    std::env::split_paths(&path).map(|folder| folder.join(program)).find(|file| file.is_file())
}

/// One number in a file of the kernel about a group, such as `memory.current`.
fn value(folder: &Path, name: &str) -> Option<u64> {
    std::fs::read_to_string(folder.join(name)).ok()?.trim().parse().ok()
}

fn label(program: &Heavy) -> String {
    let words = match program {
        Heavy::Thread { thread } => format!("claude-{thread}"),
        Heavy::Terminal { terminal } => format!("terminal-{terminal}"),
        Heavy::Language { language, .. } => format!("language-{language}"),
        Heavy::Test { .. } => "test".into(),
        Heavy::Debug { .. } => "debug".into(),
        Heavy::App => "claude".into(),
    };
    words.chars().map(|c| if c.is_ascii_alphanumeric() || "-_".contains(c) { c } else { '_' }).take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_unit_has_only_safe_characters() {
        assert_eq!(label(&Heavy::Thread { thread: "th_1".into() }), "claude-th_1");
        let language = Heavy::Language { repo: "r".into(), language: "C++ / é".into() };
        assert_eq!(label(&language), "language-C______");
    }

    #[test]
    fn a_group_gives_its_memory_and_a_group_without_files_gives_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let groups = Groups::new("t");
        for (name, counted) in [("a", true), ("b", false)] {
            let group = folder.path().join(name);
            std::fs::create_dir(&group).unwrap();
            if counted {
                std::fs::write(group.join("memory.current"), "1048576\n").unwrap();
                std::fs::write(group.join("memory.peak"), "2097152\n").unwrap();
            }
            let setting = "claude.memory".into();
            let stop = MemoryStop { program: Heavy::App, limit_mb: Some(256), setting, whole: false };
            let mut counts = groups.0.counts();
            let key = counts.next();
            counts.add(key, group, stop);
        }
        let app =
            ProgramMemory { program: Heavy::App, bytes: 1 << 20, peak_bytes: 2 << 20, limit_bytes: Some(256 << 20) };
        assert_eq!(groups.usage(), [app]);
    }

    #[test]
    fn no_limit_is_no_group() {
        assert!(Groups::new("t").open(Heavy::App, "claude.memory", MemoryLimit::None).is_none());
    }

    #[test]
    fn a_program_is_found_like_in_a_shell() {
        assert!(find("sh", None).is_some_and(|file| file.is_absolute()));
        assert_eq!(find("sh", Some("/nowhere")), None);
        assert_eq!(find("/nowhere/claude", None), None);
    }
}
