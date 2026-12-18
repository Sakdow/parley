use protocol::{DiffLine, FileDiff, FileStatus, Hunk};

/// Reads a text in the format of `git diff`.
pub fn parse(text: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut is_new = false;
    let (mut old, mut new) = (0, 0);
    for line in text.lines() {
        if let Some(path) = line.strip_prefix("--- ") {
            is_new = path == "/dev/null";
        } else if let Some(path) = line.strip_prefix("+++ b/") {
            files.push(FileDiff {
                path: path.into(),
                old_path: None,
                status: if is_new { FileStatus::Added } else { FileStatus::Modified },
                added: 0,
                removed: 0,
                hunks: Vec::new(),
                binary: false,
                cut: false,
            });
        } else if let Some(file) = files.last_mut() {
            if let Some(header) = line.strip_prefix("@@ ") {
                let (ranges, context) = header.split_once(" @@").unwrap_or((header, ""));
                let start = |sign: char| {
                    let range = ranges.split(' ').find_map(|part| part.strip_prefix(sign));
                    range.and_then(|r| r.split(',').next()?.parse().ok()).unwrap_or(1)
                };
                (old, new) = (start('-'), start('+'));
                let context = context.trim().to_string();
                file.hunks.push(Hunk { old_start: old, new_start: new, context, lines: Vec::new() });
            } else if let Some(hunk) = file.hunks.last_mut() {
                let mut line = line.chars();
                let mark = line.next();
                let take = |side: &mut u32, on: bool| {
                    *side += u32::from(on);
                    on.then(|| *side - 1)
                };
                let kept = DiffLine {
                    old: take(&mut old, mark != Some('+')),
                    new: take(&mut new, mark != Some('-')),
                    text: line.collect(),
                };
                file.added += u32::from(mark == Some('+'));
                file.removed += u32::from(mark == Some('-'));
                hunk.lines.push(kept);
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_the_lines_follow_the_header() {
        let files = parse("--- a/a.ts\n+++ b/a.ts\n@@ -10,2 +12,3 @@ fn a\n same\n-old\n+new\n+more\n");
        let lines: Vec<_> = files[0].hunks[0].lines.iter().map(|l| (l.old, l.new)).collect();
        assert_eq!(lines, [(Some(10), Some(12)), (Some(11), None), (None, Some(13)), (None, Some(14))]);
        assert_eq!((files[0].added, files[0].removed), (2, 1));
    }
}
