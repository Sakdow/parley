use crate::limits::MAX_FILE_LINES;
use protocol::{DiffLine, FileDiff, FileStatus, Hunk};

/// Reads the output of `git diff` that the forge returns for a pull request.
#[tracing::instrument(skip_all, fields(bytes = text.len()))]
pub fn parse_diff(text: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut open: Option<Cursor> = None;
    for line in text.split('\n') {
        if let (Some(file), Some(cursor)) = (files.last_mut(), open.as_mut()) {
            if cursor.take(file, line) {
                continue;
            }
            open = None;
        }
        if let Some(names) = line.strip_prefix("diff --git ") {
            files.push(start(names));
        } else if let Some(file) = files.last_mut() {
            open = read_header(file, line.trim_end_matches('\r'));
        }
    }
    for file in &mut files {
        if file.hunks.iter().map(|h| h.lines.len()).sum::<usize>() > MAX_FILE_LINES {
            file.cut = true;
            file.hunks.clear();
        }
    }
    files
}

/// The place in a hunk. The counts of its header say where it ends, so a removed line `-- x` is not a file header.
struct Cursor {
    old: u32,
    new: u32,
    old_left: u32,
    new_left: u32,
}

impl Cursor {
    fn take(&mut self, file: &mut FileDiff, line: &str) -> bool {
        if line.starts_with('\\') {
            return true;
        }
        if self.old_left == 0 && self.new_left == 0 {
            return false;
        }
        let (mark, text) = line.split_at_checked(1).unwrap_or((" ", ""));
        let (in_old, in_new) = match mark {
            "-" => (true, false),
            "+" => (false, true),
            " " => (true, true),
            _ => return false,
        };
        let number = |on: bool, next: &mut u32, left: &mut u32| {
            on.then(|| {
                *left = left.saturating_sub(1);
                *next += 1;
                *next - 1
            })
        };
        let old = number(in_old, &mut self.old, &mut self.old_left);
        let new = number(in_new, &mut self.new, &mut self.new_left);
        file.added += u32::from(old.is_none());
        file.removed += u32::from(new.is_none());
        if let Some(hunk) = file.hunks.last_mut() {
            hunk.lines.push(DiffLine { old, new, text: text.trim_end_matches('\r').to_string() });
        }
        true
    }
}

fn start(names: &str) -> FileDiff {
    let path = new_name(names).unwrap_or_default();
    FileDiff {
        path,
        old_path: None,
        status: FileStatus::Modified,
        added: 0,
        removed: 0,
        hunks: Vec::new(),
        binary: false,
        cut: false,
    }
}

/// `a/x b/x` is ambiguous when the name has a space. Both halves are equal when the file keeps its name, and the
/// headers `rename` or `+++` give the name in the other cases.
fn new_name(names: &str) -> Option<String> {
    if names.starts_with('"') {
        return Some(clean(names.rsplit_once(" \"").map_or(names, |(_, b)| b).trim_matches('"'), true));
    }
    let half = names.len() / 2;
    let same = names.get(..half).zip(names.get(half + 1..)).filter(|(a, b)| a.get(2..) == b.get(2..));
    let new = same.map(|(_, b)| b).or_else(|| names.rsplit_once(" b/").map(|(_, b)| b))?;
    Some(new.strip_prefix("b/").unwrap_or(new).to_string())
}

fn read_header(file: &mut FileDiff, line: &str) -> Option<Cursor> {
    if let Some(header) = line.strip_prefix("@@ ") {
        let (ranges, context) = header.split_once("@@")?;
        let mut ranges = ranges.split_whitespace();
        let (old, old_left) = range(ranges.next()?.strip_prefix('-')?)?;
        let (new, new_left) = range(ranges.next()?.strip_prefix('+')?)?;
        file.hunks.push(Hunk { old_start: old, new_start: new, context: context.trim().into(), lines: Vec::new() });
        return Some(Cursor { old, new, old_left, new_left });
    }
    let name = |text: &str| match text.strip_prefix('"').and_then(|t| t.strip_suffix('"')) {
        Some(quoted) => clean(quoted, false),
        None => text.to_string(),
    };
    if line.starts_with("new file mode") {
        file.status = FileStatus::Added;
    } else if line.starts_with("deleted file mode") {
        file.status = FileStatus::Deleted;
    } else if let Some(old) = line.strip_prefix("rename from ") {
        (file.status, file.old_path) = (FileStatus::Renamed, Some(name(old)));
    } else if let Some(new) = line.strip_prefix("rename to ") {
        file.path = name(new);
    } else if let Some(new) = line.strip_prefix("+++ ").filter(|n| *n != "/dev/null") {
        // Git adds a tab after a name with a space.
        let new = name(new.trim_end_matches('\t'));
        file.path = new.strip_prefix("b/").map(String::from).unwrap_or(new);
    } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
        file.binary = true;
    }
    None
}

fn range(text: &str) -> Option<(u32, u32)> {
    let (start, count) = text.split_once(',').unwrap_or((text, "1"));
    Some((start.parse().ok()?, count.parse().ok()?))
}

/// Git writes a name that is not ASCII between quotes, with octal bytes.
fn clean(text: &str, prefixed: bool) -> String {
    let mut bytes = Vec::new();
    let mut chars = text.bytes().peekable();
    while let Some(byte) = chars.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match chars.next() {
            Some(b't') => bytes.push(b'\t'),
            Some(b'n') => bytes.push(b'\n'),
            Some(first @ b'0'..=b'3') => {
                let mut value = first - b'0';
                for _ in 0..2 {
                    value = value.wrapping_mul(8) + chars.next().unwrap_or(b'0').wrapping_sub(b'0');
                }
                bytes.push(value);
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    let text = String::from_utf8_lossy(&bytes).into_owned();
    match text.strip_prefix("b/") {
        Some(short) if prefixed => short.to_string(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::LineKind;

    #[test]
    fn the_lines_have_the_numbers_of_both_files() {
        let files = parse_diff(
            "diff --git a/a.py b/a.py\nindex 1..2 100644\n--- a/a.py\n+++ b/a.py\n@@ -10,3 +10,4 @@ def run():\n same\n-old\n+new\n+more\n end\n@@ -40 +41 @@\n-x\n+y\n",
        );
        let [file] = files.as_slice() else { panic!("{files:?}") };
        assert_eq!((file.path.as_str(), file.added, file.removed), ("a.py", 3, 2));
        assert_eq!(file.hunks[0].context, "def run():");
        let numbers: Vec<_> = file.hunks[0].lines.iter().map(|l| (l.old, l.new)).collect();
        assert_eq!(
            numbers,
            [(Some(10), Some(10)), (Some(11), None), (None, Some(11)), (None, Some(12)), (Some(12), Some(13))]
        );
        assert_eq!(file.hunks[1].lines[1].new, Some(41));
    }

    #[test]
    fn a_line_that_looks_like_a_header_stays_a_line() {
        let files = parse_diff(
            "diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1,2 +1,2 @@\n--- a comment\n-diff --git a/x b/x\n+++ b\n+z\ndiff --git a/r b/r\n--- a/r\n+++ b/r\n@@ -1 +1 @@\n-1\n+2\n",
        );
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].hunks[0].lines[0].text, "-- a comment");
        assert_eq!((files[0].added, files[0].removed), (2, 2));
    }

    #[test]
    fn the_status_comes_from_the_headers() {
        let files = parse_diff(
            "diff --git a/new.ts b/new.ts\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ b/new.ts\n@@ -0,0 +1 @@\n+a\n\\ No newline at end of file\n\
             diff --git a/gone.ts b/gone.ts\ndeleted file mode 100644\nindex 1..0\n--- a/gone.ts\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n\
             diff --git a/before.ts b/after.ts\nsimilarity index 100%\nrename from before.ts\nrename to after.ts\n\
             diff --git a/logo.png b/logo.png\nindex 1..2 100644\nBinary files a/logo.png and b/logo.png differ\n",
        );
        let seen: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status)).collect();
        assert_eq!(
            seen,
            [
                ("new.ts", FileStatus::Added),
                ("gone.ts", FileStatus::Deleted),
                ("after.ts", FileStatus::Renamed),
                ("logo.png", FileStatus::Modified)
            ]
        );
        assert_eq!(files[0].hunks[0].lines.len(), 1);
        assert_eq!(files[1].hunks[0].lines[0].kind(), LineKind::Removed);
        assert_eq!(files[2].old_path.as_deref(), Some("before.ts"));
        assert!(files[3].binary);
    }

    #[test]
    fn a_name_can_have_spaces_and_accents() {
        let files = parse_diff(
            "diff --git a/my file.md b/my file.md\n--- a/my file.md\t\n+++ b/my file.md\t\n@@ -1 +1 @@\n-a\n+b\n\
             diff --git \"a/\\303\\251t\\303\\251.md\" \"b/\\303\\251t\\303\\251.md\"\nnew file mode 100644\nindex 0..1\n",
        );
        let names: Vec<_> = files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, ["my file.md", "été.md"]);
    }

    #[test]
    fn an_empty_context_line_can_lose_its_space() {
        let files = parse_diff("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@\n-a\n+b\n\n c\n");
        assert_eq!(files[0].hunks[0].lines.len(), 4);
        assert_eq!(files[0].hunks[0].lines[3].new, Some(3));
    }

    #[test]
    fn a_file_that_is_too_long_keeps_its_counts() {
        let count = MAX_FILE_LINES + 1;
        let body = "+x\n".repeat(count);
        let files = parse_diff(&format!("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -0,0 +1,{count} @@\n{body}"));
        assert!(files[0].cut && files[0].hunks.is_empty());
        assert_eq!(files[0].added as usize, count);
    }

    #[test]
    fn text_that_is_not_a_diff_gives_nothing() {
        assert!(parse_diff("").is_empty());
        assert!(parse_diff("<!doctype html>\n<p>Sign in</p>").is_empty());
    }
}
