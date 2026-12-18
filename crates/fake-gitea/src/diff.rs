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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_headers_do_not_count_as_changes() {
        let diff = "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n a\n-b\n+c\ndiff --git a/y b/y\n--- a/y\n+++ b/y\n@@ -0,0 +1 @@\n+z\n";
        assert_eq!(size(diff), Size { added: 2, removed: 1, files: 2 });
        assert_eq!(size(""), Size::default());
    }
}
