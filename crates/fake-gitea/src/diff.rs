#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    pub added: usize,
    pub removed: usize,
    pub files: usize,
}

pub fn size(diff: &str) -> Size {
    let mut size = Size::default();
    let mut in_hunk = false;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            size.files += 1;
            in_hunk = false;
        } else if line.starts_with("@@") {
            in_hunk = true;
        } else if in_hunk && line.starts_with('+') {
            size.added += 1;
        } else if in_hunk && line.starts_with('-') {
            size.removed += 1;
        }
    }
    size
}

struct Line<'a> {
    old: u32,
    new: u32,
    /// With its sign.
    text: &'a str,
}

/// The hunks of one file. Each line has the numbers that it has or would have on both sides.
fn hunks<'a>(diff: &'a str, path: &str) -> Vec<Vec<Line<'a>>> {
    let (mut hunks, mut is_file, mut old, mut new) = (Vec::<Vec<Line>>::new(), false, 0, 0);
    for text in diff.lines() {
        if text.starts_with("diff --git ") {
            is_file = text.ends_with(&format!(" b/{path}")) || text.contains(&format!(" a/{path} "));
        } else if let Some(at) = text.strip_prefix("@@ -").filter(|_| is_file) {
            let mut starts = at.split([' ', ',', '+']).filter_map(|word| word.parse::<u32>().ok());
            old = starts.next().unwrap_or(1);
            let new_side = at.split_once('+').map_or("1", |(_, rest)| rest);
            new = new_side.split([',', ' ']).next().and_then(|word| word.parse().ok()).unwrap_or(1);
            hunks.push(Vec::new());
        } else if let Some(hunk) = hunks.last_mut().filter(|_| is_file && text.starts_with(['+', '-', ' '])) {
            hunk.push(Line { old, new, text });
            old += u32::from(!text.starts_with('+'));
            new += u32::from(!text.starts_with('-'));
        }
    }
    hunks
}

fn is_at(line: &Line, wanted: i64) -> bool {
    if wanted < 0 {
        !line.text.starts_with('+') && i64::from(line.old) == -wanted
    } else {
        !line.text.starts_with('-') && i64::from(line.new) == wanted
    }
}

/// The hunk of a line as Gitea keeps it with a comment: 4 lines at most, and the last one is the line. Less than 0 is a
/// line of the old file. Empty when the difference does not have the line.
pub fn around(diff: &str, path: &str, line: i64) -> String {
    for hunk in hunks(diff, path) {
        let Some(end) = hunk.iter().position(|one| is_at(one, line)) else { continue };
        let kept = &hunk[end.saturating_sub(3)..=end];
        let count = |sign: char| kept.iter().filter(|one| !one.text.starts_with(sign)).count();
        let (old, new) = (kept[0].old, kept[0].new);
        let texts: Vec<_> = kept.iter().map(|one| one.text).collect();
        return format!("@@ -{old},{} +{new},{} @@\n{}", count('+'), count('-'), texts.join("\n"));
    }
    String::new()
}

/// The code of a line, without its sign.
pub fn code<'a>(diff: &'a str, path: &str, line: i64) -> Option<&'a str> {
    let hunks = hunks(diff, path);
    hunks.iter().flatten().find(|one| is_at(one, line)).map(|one| &one.text[1..])
}

/// The new file has this code on one of its lines.
pub fn has(diff: &str, path: &str, code: &str) -> bool {
    hunks(diff, path).iter().flatten().any(|one| !one.text.starts_with('-') && &one.text[1..] == code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_keeps_the_lines_before_its_line() {
        let diff = "diff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -1 +1 @@\n-n\n+m\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n\
                    @@ -10,5 +20,6 @@ fn a()\n one\n two\n-three\n+drei\n+vier\n four\n five\n";
        assert_eq!(around(diff, "x", 23), "@@ -11,2 +21,3 @@\n two\n-three\n+drei\n+vier");
        assert_eq!(around(diff, "x", -12), "@@ -10,3 +20,2 @@\n one\n two\n-three");
        assert_eq!(around(diff, "x", 40), "");
        assert_eq!((code(diff, "x", 22), code(diff, "y", 1), code(diff, "z", 1)), (Some("drei"), Some("m"), None));
        assert!(has(diff, "x", "four") && !has(diff, "x", "three"));
    }

    #[test]
    fn the_file_headers_do_not_count_as_changes() {
        let diff = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n a\n-b\n+c\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -0,0 +1 @@\n+z\n";
        assert_eq!(size(diff), Size { added: 2, removed: 1, files: 2 });
        assert_eq!(size(""), Size::default());
    }
}
