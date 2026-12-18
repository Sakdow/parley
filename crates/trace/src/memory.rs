//! The memory of this process, by kind. On Linux, the kernel gives each part of the memory in `/proc/self/smaps`, with
//! the file that it comes from. A part that other processes share counts for its share only.
//!
//! A graphics chip in the processor keeps its buffers in the memory of the computer, outside these parts. Its driver
//! gives their size in `/proc/self/fdinfo`.

use protocol::{MemoryKind, ProcessMemory};
use std::collections::BTreeSet;

/// The memory of this process. Empty where the system has no simple way to read it.
pub fn usage() -> ProcessMemory {
    let read = |path| std::fs::read_to_string(path).unwrap_or_default();
    let mut kinds = kinds(&read("/proc/self/smaps"));
    let entries = std::fs::read_dir("/proc/self/fdinfo").into_iter().flatten().flatten();
    let driver = graphics(entries.map(|entry| std::fs::read_to_string(entry.path()).unwrap_or_default()));
    let mapped = kinds.iter().find(|(kind, _)| *kind == MemoryKind::Graphics).map_or(0, |(_, bytes)| *bytes);
    // The driver also counts the buffers that the process maps, so only the rest is new.
    let unmapped = driver.saturating_sub(mapped);
    if unmapped > 0 {
        match kinds.iter_mut().find(|(kind, _)| *kind == MemoryKind::Graphics) {
            Some((_, bytes)) => *bytes += unmapped,
            None => kinds.push((MemoryKind::Graphics, unmapped)),
        }
    }
    let memory = ProcessMemory { kinds, peak_bytes: 0 };
    let peak = kilobytes(&read("/proc/self/status"), "VmHWM:") * 1024 + unmapped;
    ProcessMemory { peak_bytes: peak.max(memory.bytes()), ..memory }
}

/// The memory of the computer.
pub fn computer() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
    Some(line.trim().trim_end_matches("kB").trim().parse::<u64>().ok()? * 1024)
}

/// Writes the memory of this process in the log.
pub fn log(memory: &ProcessMemory) {
    let part = |kind| memory.kinds.iter().find(|(known, _)| *known == kind).map_or(0, |(_, bytes)| bytes >> 20);
    tracing::info!(
        target: "memory",
        mb = memory.bytes() >> 20,
        peak_mb = memory.peak_bytes >> 20,
        data_mb = part(MemoryKind::Data),
        graphics_mb = part(MemoryKind::Graphics),
        code_mb = part(MemoryKind::Code),
        files_mb = part(MemoryKind::Files),
        "memory"
    );
}

fn kinds(smaps: &str) -> Vec<(MemoryKind, u64)> {
    let mut kinds: Vec<(MemoryKind, u64)> = MemoryKind::ALL.iter().map(|kind| (*kind, 0)).collect();
    let mut current = MemoryKind::Data;
    for line in smaps.lines() {
        if let Some(path) = mapping(line) {
            current = kind(path);
        } else if let Some(value) = line.strip_prefix("Pss:") {
            let bytes = value.trim().trim_end_matches("kB").trim().parse::<u64>().unwrap_or(0) * 1024;
            if let Some((_, total)) = kinds.iter_mut().find(|(kind, _)| *kind == current) {
                *total += bytes;
            }
        }
    }
    kinds.retain(|(_, bytes)| *bytes > 0);
    kinds
}

/// The file of a line that starts a part, such as `7f00-7f10 r-xp 00000000 08:01 42 /usr/lib/libc.so.6`.
/// An anonymous part has an empty file. `None` for the other lines.
fn mapping(line: &str) -> Option<&str> {
    let (range, mut rest) = line.split_once(' ')?;
    let (start, end) = range.split_once('-')?;
    if !start.bytes().chain(end.bytes()).all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    // The access, the offset, the device and the node come before the file.
    for _ in 0..4 {
        rest = rest.trim_start();
        rest = rest.find(' ').map_or("", |space| &rest[space..]);
    }
    Some(rest.trim())
}

fn kind(path: &str) -> MemoryKind {
    let path = path.strip_suffix(" (deleted)").unwrap_or(path);
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    if path.is_empty() || path.starts_with("[heap]") || path.starts_with("[stack") || path.starts_with("[anon") {
        MemoryKind::Data
    } else if ["/dev/dri/", "/dev/nvidia", "/memfd:", "anon_inode:"].iter().any(|start| path.starts_with(start)) {
        MemoryKind::Graphics
    } else if path.starts_with('[') || name.ends_with(".so") || name.contains(".so.") || is_program(path) {
        MemoryKind::Code
    } else {
        MemoryKind::Files
    }
}

/// The memory of the computer that the graphics driver holds for this process. Each open file of the driver gives its
/// client, and two files of the same client give the same numbers. The memory of a graphics card does not count.
fn graphics(fdinfo: impl Iterator<Item = String>) -> u64 {
    let mut clients = BTreeSet::new();
    let mut total = 0;
    for text in fdinfo {
        let field = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)).map(str::trim);
        let Some(client) = field("drm-client-id:") else { continue };
        if !clients.insert(client.to_owned()) {
            continue;
        }
        for line in text.lines() {
            let Some((region, value)) = line.strip_prefix("drm-resident-").and_then(|rest| rest.split_once(':')) else {
                continue;
            };
            if ["system", "gtt", "cpu"].iter().any(|start| region.starts_with(start)) {
                total += size(value);
            }
        }
    }
    total
}

/// A size of the driver, such as `110036 KiB`. Without a unit, it is in bytes.
fn size(value: &str) -> u64 {
    let mut words = value.split_whitespace();
    let number: u64 = words.next().and_then(|number| number.parse().ok()).unwrap_or(0);
    let unit = match words.next() {
        Some("KiB") => 1 << 10,
        Some("MiB") => 1 << 20,
        Some("GiB") => 1 << 30,
        _ => 1,
    };
    number * unit
}

fn is_program(path: &str) -> bool {
    std::env::current_exe().is_ok_and(|program| program.as_os_str() == path)
}

fn kilobytes(status: &str, field: &str) -> u64 {
    let line = status.lines().find_map(|line| line.strip_prefix(field)).unwrap_or_default();
    line.trim().trim_end_matches("kB").trim().parse().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMAPS: &str = "\
5e8dcf2d2000-5e8de71ba000 rw-p 00000000 00:00 0                          [heap]
Size:             382108 kB
Rss:              382100 kB
Pss:              382100 kB
VmFlags: rd wr mr mw me ac sd
7c57ec000000-7c57effff000 rw-p 00000000 00:00 0
Pss:               65532 kB
7c5800000000-7c5800100000 rw-s 00000000 00:06 1234                       /memfd:wayland-shm (deleted)
Pss:                4000 kB
7c5900000000-7c5900100000 rw-s 10000000 00:06 17                         /dev/dri/renderD128
Pss:                2000 kB
7c5a00000000-7c5a00100000 r--p 00000000 08:01 99                         /usr/share/fonts/Inter Variable.TTF
Pss:                1000 kB
7c5b00000000-7c5b00100000 r-xp 00000000 08:01 98                         /usr/lib/x86_64-linux-gnu/libc.so.6
Pss:                 500 kB
7c5c00000000-7c5c00100000 r--p 00000000 08:01 97                         /usr/lib/locale/locale-archive
Pss:                 300 kB
7ffd00000000-7ffd00001000 r-xp 00000000 00:00 0                          [vdso]
Pss:                   4 kB
";

    #[test]
    fn each_part_of_the_memory_has_its_kind() {
        let kinds = kinds(SMAPS);
        let kib = |kind| kinds.iter().find(|(known, _)| *known == kind).map(|(_, bytes)| bytes / 1024);
        assert_eq!(kib(MemoryKind::Data), Some(382_100 + 65_532));
        assert_eq!(kib(MemoryKind::Graphics), Some(6_000));
        assert_eq!(kib(MemoryKind::Code), Some(504));
        assert_eq!(kib(MemoryKind::Files), Some(1_300), "a font is a file like the others");
    }

    #[test]
    fn the_driver_counts_each_client_once_and_only_the_memory_of_the_computer() {
        let client = |id: u32, system: &str| {
            format!("pos:\t0\nflags:\t02\ndrm-driver:\ti915\ndrm-client-id:\t{id}\ndrm-resident-system0:\t{system}\n")
        };
        let card = "drm-driver:\tamdgpu\ndrm-client-id:\t9\ndrm-resident-vram:\t512 MiB\ndrm-resident-gtt:\t2 MiB\n";
        let files = [client(3, "4 MiB"), client(3, "4 MiB"), client(4, "1024"), card.into(), "pos:\t0\n".into()];
        assert_eq!(graphics(files.into_iter()), (4 << 20) + 1024 + (2 << 20));
    }

    #[test]
    fn a_line_of_numbers_does_not_start_a_part() {
        assert_eq!(mapping("Pss:   12 kB"), None);
        assert_eq!(mapping("VmFlags: rd wr mr"), None);
        assert_eq!(mapping("7c57ec000000-7c57effff000 rw-p 00000000 00:00 0"), Some(""));
        assert_eq!(mapping("7c-7d r--p 0 08:01 9   /a b/c d.ttf"), Some("/a b/c d.ttf"));
    }

    #[test]
    fn this_process_has_some_memory() {
        let memory = usage();
        if cfg!(target_os = "linux") {
            assert!(memory.bytes() > 0 && memory.peak_bytes >= memory.bytes() / 2, "{memory:?}");
        }
    }
}
