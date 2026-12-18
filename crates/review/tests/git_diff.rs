//! Compares the reader of diffs with what Git says about the same changes.
#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

use protocol::{DiffSide, FileStatus};
use review::{
    anchor::{Follow, follow},
    parse_diff,
};
use std::{fs, path::Path, process::Command};

struct Repo(tempfile::TempDir);

impl Repo {
    fn new() -> Option<Self> {
        if Command::new("git").arg("--version").output().is_err() {
            eprintln!("skipped: this test needs git");
            return None;
        }
        let repo = Self(tempfile::tempdir().unwrap());
        repo.git(&["init", "-q"]);
        Some(repo)
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(self.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", self.path())
            .args(["-c", "user.name=test", "-c", "user.email=test@localhost"])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8(output.stdout).unwrap()
    }

    fn write(&self, name: &str, text: impl AsRef<[u8]>) {
        let path = self.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "change"]);
    }
}

fn lines(count: usize) -> String {
    (1..=count).map(|i| format!("line number {i}\n")).collect()
}

#[test]
fn the_files_and_the_counts_are_the_ones_of_git() {
    let Some(repo) = Repo::new() else { return };
    repo.write("src/kept.ts", lines(60));
    repo.write("src/gone.ts", "const a = 1;\n-- a comment\n++ b\n");
    repo.write("src/before.ts", lines(30));
    repo.write("docs/été à la mer.md", "un\ndeux");
    repo.write("logo.bin", [0_u8, 1, 2, 0]);
    repo.commit();
    let edited = lines(60).replace("line number 3\n", "").replace("line number 50\n", "changed\nand more\n");
    repo.write("src/kept.ts", edited);
    fs::remove_file(repo.path().join("src/gone.ts")).unwrap();
    fs::rename(repo.path().join("src/before.ts"), repo.path().join("src/after.ts")).unwrap();
    repo.write("docs/été à la mer.md", "un\ntrois");
    repo.write("logo.bin", [0_u8, 9, 9, 0]);
    repo.write("empty.txt", "");
    repo.write("with space.md", "x\n");
    repo.commit();

    let files = parse_diff(&repo.git(&["diff", "HEAD~1", "HEAD"]));
    let seen: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status, f.binary)).collect();
    assert_eq!(
        seen,
        [
            ("docs/été à la mer.md", FileStatus::Modified, false),
            ("empty.txt", FileStatus::Added, false),
            ("logo.bin", FileStatus::Modified, true),
            ("src/after.ts", FileStatus::Renamed, false),
            ("src/gone.ts", FileStatus::Deleted, false),
            ("src/kept.ts", FileStatus::Modified, false),
            ("with space.md", FileStatus::Added, false),
        ]
    );
    let counts = files.iter().filter(|f| !f.binary).map(|f| format!("{}\t{}", f.added, f.removed));
    let numstat = repo.git(&["diff", "--numstat", "HEAD~1", "HEAD"]);
    let expected = numstat.lines().filter(|l| !l.starts_with('-')).map(|l| l.rsplit_once('\t').unwrap().0.to_string());
    assert_eq!(counts.collect::<Vec<_>>(), expected.collect::<Vec<_>>());
}

#[test]
fn each_line_has_the_number_that_it_has_in_the_file() {
    let Some(repo) = Repo::new() else { return };
    repo.write("a.txt", lines(80));
    repo.commit();
    let new = lines(80).replace("line number 5\n", "five\nfive and a half\n").replace("line number 70\n", "");
    repo.write("a.txt", &new);
    let files = parse_diff(&repo.git(&["diff"]));
    let (old, new) = (lines(80), new);
    let (old, new): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    for line in files[0].hunks.iter().flat_map(|h| &h.lines) {
        assert!(line.old.is_none_or(|n| old[n as usize - 1] == line.text), "{line:?}");
        assert!(line.new.is_none_or(|n| new[n as usize - 1] == line.text), "{line:?}");
    }
}

#[test]
fn a_draft_follows_its_line_after_a_push() {
    let Some(repo) = Repo::new() else { return };
    let source = |extra: &str, total: &str| {
        format!(
            "import a;\n{extra}\nfunction sum(lines) {{\n  let total = 0;\n  for (const l of lines) {{\n    {total}\n  }}\n  return total;\n}}\n"
        )
    };
    repo.write("sum.ts", "import a;\n");
    repo.commit();
    repo.write("sum.ts", source("", "total += l.price;"));
    let before = parse_diff(&repo.git(&["diff"]));
    let draft = |text: &str| {
        let line = before[0].hunks.iter().flat_map(|h| &h.lines).find(|l| l.text == text).unwrap();
        protocol::Anchor { path: "sum.ts".into(), side: DiffSide::New, line: line.new.unwrap(), text: text.into() }
    };

    repo.write("sum.ts", source("import b;\nimport c;\n", "total += l.price * l.count;"));
    let after = parse_diff(&repo.git(&["diff"]));
    let end = draft("  return total;");
    let moved = protocol::Anchor { line: end.line + 2, ..end.clone() };
    assert_eq!(follow(&end, &before, &after), Follow::Moved(moved));
    assert_eq!(follow(&draft("    total += l.price;"), &before, &after), Follow::Lost);
}
