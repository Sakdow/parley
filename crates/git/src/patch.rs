//! Reads the text of `git diff` into [`FileDiff`]. Pure, so it also reads a patch that does not come from this crate.
//!
//! The text of a line keeps a carriage return at its end. The mark of a missing last newline is not kept.

use crate::limits;
use protocol::{DiffLine, FileDiff, FileStatus, Hunk};
use std::{borrow::Cow, io, io::BufRead};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub file_lines: u32,
    pub file_bytes: usize,
    pub total_lines: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file_lines: limits::DIFF_FILE_LINES,
            file_bytes: limits::DIFF_FILE_BYTES,
            total_lines: limits::DIFF_TOTAL_LINES,
        }
    }
}

/// The patch must have the prefixes `a/` and `b/`.
pub fn parse(patch: &[u8], limits: Limits) -> Vec<FileDiff> {
    // A slice is a reader that never fails.
    read(&mut &*patch, limits).unwrap_or_default()
}

pub(crate) fn read(reader: &mut impl BufRead, limits: Limits) -> io::Result<Vec<FileDiff>> {
    let mut parser = Parser { limits, ..Parser::default() };
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line)? > 0 {
        parser.line(line.strip_suffix(b"\n").unwrap_or(&line));
        line.clear();
    }
    parser.close_file();
    Ok(parser.files)
}

#[derive(Default)]
struct Parser {
    limits: Limits,
    files: Vec<FileDiff>,
    total_lines: u32,
    current: Option<FileDiff>,
    file_lines: u32,
    file_bytes: usize,
    hunk: Option<OpenHunk>,
}

/// The lines that the header of the hunk announces and that did not arrive yet.
struct OpenHunk {
    old_left: u32,
    new_left: u32,
    old_line: u32,
    new_line: u32,
}

impl Parser {
    fn line(&mut self, line: &[u8]) {
        // The counts decide where a hunk ends: a removed line `-- a` looks like a header `--- a`.
        if self.hunk.as_ref().is_some_and(|hunk| hunk.old_left > 0 || hunk.new_left > 0) {
            if self.hunk_line(line) {
                return;
            }
            self.hunk = None;
        }
        if let Some(names) = line.strip_prefix(b"diff --git ") {
            self.close_file();
            self.current = Some(new_file(header_path(names)));
        } else if line.starts_with(b"@@ -") {
            self.open_hunk(line);
        } else if let Some(file) = &mut self.current {
            file_header(line, file);
        }
    }

    fn open_hunk(&mut self, line: &[u8]) {
        let (Some(file), Some(header)) = (&mut self.current, hunk_header(line)) else { return };
        if !file.cut {
            file.hunks.push(Hunk {
                old_start: header.old_start,
                new_start: header.new_start,
                context: text(header.context),
                lines: Vec::with_capacity(header.old_count.max(header.new_count).min(1024) as usize),
            });
        }
        self.hunk = Some(OpenHunk {
            old_left: header.old_count,
            new_left: header.new_count,
            old_line: header.old_start,
            new_line: header.new_start,
        });
    }

    /// `false` if the line cannot be a part of a hunk.
    fn hunk_line(&mut self, line: &[u8]) -> bool {
        let (Some(file), Some(hunk)) = (&mut self.current, &mut self.hunk) else { return false };
        let (mark, content) = match line.split_first() {
            Some((mark, content)) => (*mark, content),
            None => (b' ', line),
        };
        let mut numbers = (None, None);
        if matches!(mark, b' ' | b'-') {
            numbers.0 = Some(hunk.old_line);
            hunk.old_line += 1;
            hunk.old_left = hunk.old_left.saturating_sub(1);
        }
        if matches!(mark, b' ' | b'+') {
            numbers.1 = Some(hunk.new_line);
            hunk.new_line += 1;
            hunk.new_left = hunk.new_left.saturating_sub(1);
        }
        match mark {
            b' ' => {}
            b'-' => file.removed += 1,
            b'+' => file.added += 1,
            b'\\' => return true,
            _ => return false,
        }
        self.file_lines += 1;
        self.file_bytes += content.len();
        if !file.cut {
            if self.file_lines > self.limits.file_lines
                || self.file_bytes > self.limits.file_bytes
                || self.total_lines + self.file_lines > self.limits.total_lines
            {
                file.cut = true;
                file.hunks = Vec::new();
            } else if let Some(last) = file.hunks.last_mut() {
                last.lines.push(DiffLine { old: numbers.0, new: numbers.1, text: text(content) });
            }
        }
        true
    }

    fn close_file(&mut self) {
        self.hunk = None;
        let Some(file) = self.current.take() else { return };
        if !file.cut {
            self.total_lines += self.file_lines;
        }
        (self.file_lines, self.file_bytes) = (0, 0);
        match self.files.last_mut() {
            // Git writes a file that becomes a link, or the opposite, as a deletion and an addition.
            Some(last)
                if last.path == file.path && (last.status, file.status) == (FileStatus::Deleted, FileStatus::Added) =>
            {
                last.status = FileStatus::Modified;
                last.added += file.added;
                last.removed += file.removed;
                last.binary |= file.binary;
                last.cut |= file.cut;
                last.hunks.extend(file.hunks);
                if last.cut {
                    last.hunks = Vec::new();
                }
            }
            _ => self.files.push(file),
        }
    }
}

fn new_file(path: String) -> FileDiff {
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

fn file_header(line: &[u8], file: &mut FileDiff) {
    if line.starts_with(b"new file mode ") {
        file.status = FileStatus::Added;
    } else if line.starts_with(b"deleted file mode ") {
        file.status = FileStatus::Deleted;
    } else if let Some(path) = line.strip_prefix(b"rename from ") {
        file.status = FileStatus::Renamed;
        file.old_path = Some(text(&unquote(path)));
    } else if let Some(path) = line.strip_prefix(b"copy from ") {
        file.status = FileStatus::Added;
        file.old_path = Some(text(&unquote(path)));
    } else if let Some(path) = line.strip_prefix(b"rename to ").or_else(|| line.strip_prefix(b"copy to ")) {
        file.path = text(&unquote(path));
    } else if let Some(path) = line.strip_prefix(b"--- ").or_else(|| line.strip_prefix(b"+++ ")) {
        // Git adds a tab after a name with a space.
        let path = unquote(path.strip_suffix(b"\t").unwrap_or(path));
        let side: &[u8] = if line[0] == b'-' { b"a/" } else { b"b/" };
        if let Some(path) = path.strip_prefix(side)
            && file.old_path.is_none()
        {
            file.path = text(path);
        }
    } else if line == b"GIT binary patch" || (line.starts_with(b"Binary files ") && line.ends_with(b" differ")) {
        file.binary = true;
    }
}

/// `a/X b/X`. If the two names differ, the lines `rename` give them.
fn header_path(names: &[u8]) -> String {
    let first = if names.starts_with(b"\"") {
        unquote(&names[..quoted_len(names)]).into_owned()
    } else {
        names[..names.len() / 2].to_vec()
    };
    text(first.strip_prefix(b"a/").unwrap_or(&first))
}

/// The length of a quoted name, both quotes included.
fn quoted_len(text: &[u8]) -> usize {
    let mut escaped = false;
    for (at, byte) in text.iter().enumerate().skip(1) {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

/// Undoes the quotes that Git puts around a name with a quote, a backslash or a control character.
fn unquote(name: &[u8]) -> Cow<'_, [u8]> {
    let Some(inner) = name.strip_prefix(b"\"").and_then(|name| name.strip_suffix(b"\"")) else {
        return Cow::Borrowed(name);
    };
    let mut out = Vec::with_capacity(inner.len());
    let mut rest = inner;
    while let Some((&byte, tail)) = rest.split_first() {
        rest = tail;
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        let Some((&code, tail)) = rest.split_first() else { break };
        rest = tail;
        out.push(match code {
            b'a' => 7,
            b'b' => 8,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 11,
            b'f' => 12,
            b'r' => b'\r',
            b'0'..=b'3' => {
                let digits = rest.iter().take(2).take_while(|digit| matches!(digit, b'0'..=b'7')).count();
                let value = rest[..digits].iter().fold(code - b'0', |value, digit| value * 8 + (digit - b'0'));
                rest = &rest[digits..];
                value
            }
            other => other,
        });
    }
    Cow::Owned(out)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct HunkHeader<'a> {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    pub context: &'a [u8],
}

/// `@@ -1,2 +3,4 @@ context`. A count of 1 is not written.
pub(crate) fn hunk_header(line: &[u8]) -> Option<HunkHeader<'_>> {
    let rest = line.strip_prefix(b"@@ -")?;
    let end = rest.windows(3).position(|part| part == b" @@")?;
    let (old, new) = std::str::from_utf8(&rest[..end]).ok()?.split_once(" +")?;
    let range = |text: &str| -> Option<(u32, u32)> {
        match text.split_once(',') {
            Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
            None => Some((text.parse().ok()?, 1)),
        }
    };
    let ((old_start, old_count), (new_start, new_count)) = (range(old)?, range(new)?);
    let context = &rest[end + 3..];
    let context = context.strip_prefix(b" ").unwrap_or(context);
    Some(HunkHeader { old_start, old_count, new_start, new_count, context })
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(patch: &str) -> FileDiff {
        let mut files = parse(patch.as_bytes(), Limits::default());
        assert_eq!(files.len(), 1, "{files:#?}");
        files.remove(0)
    }

    /// Each line as `old new mark text`.
    fn shown(hunk: &Hunk) -> Vec<String> {
        let number = |n: Option<u32>| n.map_or("_".to_string(), |n| n.to_string());
        hunk.lines.iter().map(|l| format!("{} {} {}", number(l.old), number(l.new), l.text)).collect()
    }

    #[test]
    fn a_change_gives_both_line_numbers_and_the_context() {
        let file = one("diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n\
                        @@ -10,3 +10,4 @@ fn main() {\n same\n-old\n+new\n+more\n same\n\
                        @@ -40 +41 @@\n-x\n+y\n");
        assert_eq!((file.path.as_str(), file.status), ("src/a.rs", FileStatus::Modified));
        assert_eq!((file.added, file.removed, file.binary, file.cut), (3, 2, false, false));
        assert_eq!(file.hunks[0].context, "fn main() {");
        assert_eq!(shown(&file.hunks[0]), ["10 10 same", "11 _ old", "_ 11 new", "_ 12 more", "12 13 same"]);
        assert_eq!((file.hunks[1].old_start, file.hunks[1].new_start, file.hunks[1].context.as_str()), (40, 41, ""));
        assert_eq!(shown(&file.hunks[1]), ["40 _ x", "_ 41 y"]);
    }

    #[test]
    fn a_line_that_looks_like_a_header_stays_in_its_hunk() {
        let file = one("diff --git a/q.sql b/q.sql\n--- a/q.sql\n+++ b/q.sql\n@@ -1,3 +1,3 @@\n\
                        --- a comment\n+++ plus\n-@@ -1 +1 @@\n+diff --git a/x b/x\n same\n");
        assert_eq!((file.added, file.removed), (2, 2));
        assert_eq!(
            shown(&file.hunks[0]),
            ["1 _ -- a comment", "_ 1 ++ plus", "2 _ @@ -1 +1 @@", "_ 2 diff --git a/x b/x", "3 3 same"]
        );
    }

    #[test]
    fn a_missing_last_newline_adds_no_line() {
        let file =
            one("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n one\n-two\n\\ No newline at end of file\n\
                        +two\n\\ No newline at end of file\n");
        assert_eq!((file.added, file.removed), (1, 1));
        assert_eq!(shown(&file.hunks[0]), ["1 1 one", "2 _ two", "_ 2 two"]);
    }

    #[test]
    fn a_new_and_a_deleted_file_without_a_last_newline() {
        let patch = "diff --git a/n b/n\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+x\n\
                     \\ No newline at end of file\n\
                     diff --git a/d b/d\ndeleted file mode 100644\nindex 1..0\n--- a/d\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
        let files = parse(patch.as_bytes(), Limits::default());
        assert_eq!((files[0].path.as_str(), files[0].status, files[0].added), ("n", FileStatus::Added, 1));
        assert_eq!((files[1].path.as_str(), files[1].status, files[1].removed), ("d", FileStatus::Deleted, 1));
    }

    #[test]
    fn a_carriage_return_stays_in_the_text() {
        let file = one("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-one\r\n+one\n");
        assert_eq!(shown(&file.hunks[0]), ["1 _ one\r", "_ 1 one"]);
    }

    #[test]
    fn files_without_a_hunk() {
        let patch = "diff --git a/empty file b/empty file\nnew file mode 100644\nindex 0000000..e69de29\n\
                     diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n\
                     diff --git a/gone b/gone\ndeleted file mode 100644\nindex e69de29..0000000\n\
                     diff --git a/logo.png b/logo.png\nindex 1..2 100644\nBinary files a/logo.png and b/logo.png differ\n\
                     diff --git a/new.bin b/new.bin\nnew file mode 100644\nindex 0..2\nGIT binary patch\nliteral 3\nKcmZ\n\nliteral 0\n";
        let files = parse(patch.as_bytes(), Limits::default());
        let found: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status, f.binary)).collect();
        assert_eq!(
            found,
            [
                ("empty file", FileStatus::Added, false),
                ("run.sh", FileStatus::Modified, false),
                ("gone", FileStatus::Deleted, false),
                ("logo.png", FileStatus::Modified, true),
                ("new.bin", FileStatus::Added, true),
            ]
        );
        assert!(files.iter().all(|f| f.hunks.is_empty() && f.added == 0 && f.removed == 0));
    }

    #[test]
    fn a_rename_keeps_both_names() {
        let file = one("diff --git a/old name.rs b/b/new.rs\nsimilarity index 90%\nrename from old name.rs\n\
                        rename to b/new.rs\nindex 1..2\n--- a/old name.rs\t\n+++ b/b/new.rs\n@@ -1 +1 @@\n-a\n+b\n");
        assert_eq!((file.path.as_str(), file.old_path.as_deref()), ("b/new.rs", Some("old name.rs")));
        assert_eq!((file.status, file.added), (FileStatus::Renamed, 1));

        let pure = one("diff --git a/a b/c\nsimilarity index 100%\nrename from a\nrename to c\n");
        assert_eq!((pure.path.as_str(), pure.old_path.as_deref(), pure.added), ("c", Some("a"), 0));
    }

    #[test]
    fn names_with_spaces_quotes_and_accents() {
        let file = one(
            "diff --git a/my file b/x b/my file b/x\n--- a/my file b/x\t\n+++ b/my file b/x\t\n@@ -1 +1 @@\n-a\n+b\n",
        );
        assert_eq!(file.path, "my file b/x");
        assert_eq!(one("diff --git a/a b/a b/a b/a\nold mode 100644\nnew mode 100755\n").path, "a b/a");
        assert_eq!(one("diff --git a/été/☕.md b/été/☕.md\nnew file mode 100644\n").path, "été/☕.md");
        let quoted =
            "diff --git \"a/tab\\there \\\"q\\\" \\\\ \\303\\251\" \"b/tab\\there \\\"q\\\" \\\\ \\303\\251\"\n";
        assert_eq!(one(&format!("{quoted}old mode 100644\nnew mode 100755\n")).path, "tab\there \"q\" \\ é");
        let lines = "--- \"a/line\\nbreak\"\n+++ \"b/line\\nbreak\"\n@@ -1 +1 @@\n-a\n+b\n";
        assert_eq!(one(&format!("diff --git \"a/line\\nbreak\" \"b/line\\nbreak\"\n{lines}")).path, "line\nbreak");
        let rename = "diff --git \"a/a\\tb\" b/c\nrename from \"a\\tb\"\nrename to c\n";
        assert_eq!(one(rename).old_path.as_deref(), Some("a\tb"));
    }

    #[test]
    fn a_file_that_becomes_a_link_is_one_change() {
        let file = one("diff --git a/a b/a\ndeleted file mode 100644\n--- a/a\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n\
                        diff --git a/a b/a\nnew file mode 120000\n--- /dev/null\n+++ b/a\n@@ -0,0 +1 @@\n+target\n\
                        \\ No newline at end of file\n");
        assert_eq!((file.status, file.added, file.removed, file.hunks.len()), (FileStatus::Modified, 1, 1, 2));
    }

    #[test]
    fn a_file_over_the_limit_keeps_its_counts_only() {
        let body = |path: &str, lines: usize| {
            format!(
                "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -0,0 +1,{lines} @@\n{}",
                "+line\n".repeat(lines)
            )
        };
        let limits = Limits { file_lines: 5, file_bytes: 1000, total_lines: 8 };
        let patch = [body("a", 5), body("b", 6), body("c", 3), body("d", 1)].concat();
        let files = parse(patch.as_bytes(), limits);
        let found: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.added, f.cut, f.hunks.len())).collect();
        assert_eq!(found, [("a", 5, false, 1), ("b", 6, true, 0), ("c", 3, false, 1), ("d", 1, true, 0)]);

        let wide = format!("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -0,0 +1,2 @@\n+{}\n+x\n", "x".repeat(2000));
        let files = parse(wide.as_bytes(), limits);
        assert_eq!((files[0].added, files[0].cut), (2, true));
    }

    #[test]
    fn bytes_that_are_not_utf8_do_not_stop_the_parser() {
        let mut patch = b"diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-caf\xe9\n".to_vec();
        patch.extend(b"+caf\xc3\xa9\n");
        let files = parse(&patch, Limits::default());
        assert_eq!(files[0].hunks[0].lines[0].text, "caf\u{fffd}");
        assert_eq!(files[0].hunks[0].lines[1].text, "café");
    }

    #[test]
    fn a_broken_patch_gives_what_it_can() {
        assert!(parse(b"", Limits::default()).is_empty());
        assert!(parse(b"warning: something\n@@ -1 +1 @@\n-a\n+b\n", Limits::default()).is_empty());
        let file = one("diff --git a/a b/a\n@@ -1,9 +1,9 @@\n a\n+b\n");
        assert_eq!(file.added, 1);
        let files = parse(
            b"diff --git a/a b/a\n@@ -1,9 +1,9 @@\n a\ndiff --git a/b b/b\n@@ -1 +1 @@\n-a\n+b\n",
            Limits::default(),
        );
        assert_eq!((files.len(), files[1].added), (2, 1));
        assert_eq!(one("diff --git a/a b/a\n@@ broken @@\n+b\n").added, 0);
        assert_eq!(one("diff --git \"a/a\\").hunks.len(), 0);
    }

    #[test]
    fn an_empty_context_line_without_its_space_is_a_line() {
        let file = one("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1,3 +1,3 @@\n a\n\n-b\n+c\n");
        assert_eq!(shown(&file.hunks[0]), ["1 1 a", "2 2 ", "3 _ b", "_ 3 c"]);
    }

    #[test]
    fn a_hunk_header_without_counts() {
        let header = hunk_header(b"@@ -3 +4,0 @@ impl A @@ b").unwrap();
        assert_eq!((header.old_start, header.old_count, header.new_start, header.new_count), (3, 1, 4, 0));
        assert_eq!(header.context, b"impl A @@ b");
        assert_eq!(hunk_header(b"@@@ -1 -1 +1 @@@"), None);
    }

    #[test]
    fn a_large_patch_is_fast() {
        let file = "diff --git a/f b/f\n--- a/f\n+++ b/f\n".to_string()
            + &"@@ -1,2 +1,2 @@ fn\n same line of code\n-old line\n+new line\n".repeat(20);
        let patch = file.repeat(5_000);
        let start = std::time::Instant::now();
        let files = parse(patch.as_bytes(), Limits { total_lines: u32::MAX, ..Limits::default() });
        println!("parsed {} KB in {:?}", patch.len() / 1024, start.elapsed());
        assert_eq!(files.len(), 5_000);
    }
}
