use crate::{
    Repo,
    error::{Error, Result},
    patch::{self, Limits, hunk_header},
    run::{check_rev, items, lossy},
    standing::Change,
    temp_index::TempIndex,
};
use protocol::FileDiff;
use std::{collections::BTreeSet, fs, io::BufRead, path::Path};

const FLAGS: &[&str] = &[
    "--patch",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--submodule=short",
    "--ignore-submodules=dirty",
    "--find-renames",
    // The forge uses this algorithm, so both show the same hunks.
    "--diff-algorithm=myers",
    "--inter-hunk-context=0",
    "-l1000",
];

impl Repo {
    /// The files on the disk against `base`: staged, not staged and new files. `base` is the last commit by default.
    ///
    /// With `paths`, a rename needs both its names. With one name only it is an addition or a deletion.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), files))]
    pub fn working_diff(&self, base: Option<&str>, paths: Option<&[String]>) -> Result<Vec<FileDiff>> {
        let base = base.map(check_rev).transpose()?;
        let paths = paths.unwrap_or_default();
        let index = self.index_with_new_files(base, paths)?;
        let diff = |base: &str| {
            self.read("diff")
                .index(&index)
                .args(FLAGS)
                .args(["--unified=3", base, "--"])
                .args(paths)
                .stream(|reader| patch::read(reader, Limits::default()))
        };
        let files = self.or_empty_tree(base, diff)?;
        tracing::Span::current().record("files", files.len());
        Ok(files)
    }

    /// The size of [`Repo::working_diff`], without its text.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub(crate) fn change_size(&self, base: Option<&str>) -> Result<Change> {
        let index = self.index_with_new_files(base, &[])?;
        let flags =
            ["--shortstat", "--no-ext-diff", "--no-color", "--find-renames", "--ignore-submodules=dirty", "-l1000"];
        let text =
            self.or_empty_tree(base, |base| self.read("diff").index(&index).args(flags).args([base, "--"]).text())?;
        Ok(short_stat(&text))
    }

    /// What `head` adds since it left `base`, as a pull request shows it.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), files))]
    pub fn range_diff(&self, base: &str, head: &str) -> Result<Vec<FileDiff>> {
        let range = format!("{}...{}", check_rev(base)?, check_rev(head)?);
        let files = self
            .read("diff")
            .args(FLAGS)
            .args(["--unified=3", &range, "--"])
            .stream(|reader| patch::read(reader, Limits::default()))?;
        tracing::Span::current().record("files", files.len());
        Ok(files)
    }

    /// One hunk of the files on the disk against `base`, as Git writes it, after the header of its file. `new_start` is
    /// the first line of the hunk on the disk, as [`Repo::working_diff`] gives it.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn hunk_patch(&self, base: &str, paths: &[String], new_start: u32) -> Result<Vec<u8>> {
        let base = check_rev(base)?;
        let index = self.index_with_new_files(Some(base), paths)?;
        let call = self.read("diff").index(&index).args(FLAGS).args(["--unified=3", base, "--"]).args(paths);
        one_hunk(&call.bytes()?, new_start).ok_or_else(|| Error::NoHunk { path: paths.join(", "), line: new_start })
    }

    /// Puts a patch on the files of the disk, or takes it out with `reverse`. The index does not change, and a patch
    /// that does not fit changes no file.
    #[tracing::instrument(skip_all, fields(repo = %self.name(), reverse))]
    pub fn apply(&self, patch: &[u8], reverse: bool) -> Result<()> {
        let mut call = self.write("apply").arg("--whitespace=nowarn");
        if reverse {
            call = call.arg("--reverse");
        }
        let output = call.input(patch.to_vec()).run()?;
        if output.code == Some(0) {
            return Ok(());
        }
        let path = patch_path(patch).unwrap_or_default();
        Err(Error::HunkDoesNotFit { path, output: lossy(output.stderr.trim_ascii_end()) })
    }

    /// The last commit that both revisions hold. A line of the old side of [`Repo::range_diff`] is in this commit.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn merge_base(&self, a: &str, b: &str) -> Result<Option<String>> {
        let mut call = self.read("merge-base").args([check_rev(a)?, check_rev(b)?]);
        let output = call.run()?;
        match output.code {
            Some(0) => Ok(Some(lossy(output.stdout.trim_ascii_end()))),
            Some(1) => Ok(None),
            _ => Err(call.failed(&output)),
        }
    }

    /// Lines that differ from the last commit, from 1, both ends included. A deletion has no line.
    #[tracing::instrument(skip_all, fields(repo = %self.name()))]
    pub fn changed_lines(&self, path: &str) -> Result<Vec<(u32, u32)>> {
        self.inside(path)?;
        let paths = [path.to_string()];
        let index = self.index_with_new_files(None, &paths)?;
        self.or_empty_tree(None, |base| {
            let call = self.read("diff").index(&index).args(FLAGS).args(["--unified=0", base, "--", path]);
            call.stream(|reader| {
                let mut ranges = Vec::new();
                for line in reader.split(b'\n') {
                    ranges.extend(
                        hunk_header(&line?)
                            .filter(|hunk| hunk.new_count > 0)
                            .map(|hunk| (hunk.new_start, hunk.new_start + hunk.new_count - 1)),
                    );
                }
                Ok(ranges)
            })
        })
    }

    /// The index knows the new files, so `git diff` reads them from the disk and finds the renames.
    fn index_with_new_files(&self, base: Option<&str>, paths: &[String]) -> Result<TempIndex> {
        let index = self.temp_index()?;
        let mut missing =
            self.read("ls-files").args(["-z", "--others", "--exclude-standard", "--"]).args(paths).bytes()?;
        if let Some(base) = base {
            // A file that `base` holds can be ignored now, and then the list above does not have it.
            let gone = self
                .read("diff-index")
                .args(["--cached", "--name-only", "-z", "--no-renames", "--diff-filter=D", "--ignore-submodules=all"])
                .args([base, "--"])
                .args(paths)
                .bytes()?;
            for path in items(&gone).filter(|path| is_file(&self.root.join(lossy(path)))) {
                missing.extend(path);
                missing.push(0);
            }
        }
        let files: BTreeSet<_> = items(&missing).filter(|path| !path.ends_with(b"/")).collect();
        if files.is_empty() {
            return Ok(index);
        }
        // `git diff` reads the mode and the content of these entries from the disk and never looks for this object.
        let object = "1".repeat(self.object_id_len()?);
        let mut entries = Vec::with_capacity(missing.len() + files.len() * 64);
        for path in files {
            entries.extend_from_slice(format!("100644 {object} 0\t").as_bytes());
            entries.extend_from_slice(path);
            entries.push(0);
        }
        self.write("update-index").index(&index).args(["--replace", "-z", "--index-info"]).input(entries).done()?;
        Ok(index)
    }

    fn object_id_len(&self) -> Result<usize> {
        let config = fs::read_to_string(self.common_dir()?.join("config")).unwrap_or_default().to_lowercase();
        let sha256 =
            config.lines().any(|line| line.trim_start().starts_with("objectformat") && line.contains("sha256"));
        Ok(if sha256 { 64 } else { 40 })
    }

    /// A repository without a commit has no `HEAD`, so everything is new against the empty tree.
    fn or_empty_tree<T>(&self, base: Option<&str>, run: impl Fn(&str) -> Result<T>) -> Result<T> {
        match run(base.unwrap_or("HEAD")) {
            Err(Error::Failed { .. }) if base.is_none() && !self.has_commit("HEAD")? => {
                run(&self.read("hash-object").args(["-t", "tree", "--stdin"]).input("").text()?)
            }
            other => other,
        }
    }
}

/// ` 3 files changed, 344 insertions(+), 90 deletions(-)`, without the parts that are zero.
pub(crate) fn short_stat(text: &str) -> Change {
    let mut change = Change::default();
    for part in text.trim().split(", ") {
        let Some((count, what)) = part.split_once(' ') else { continue };
        let count = count.parse().unwrap_or(0);
        match what {
            what if what.starts_with("file") => change.files = count,
            what if what.starts_with("insertion") => change.added = count,
            _ => change.removed = count,
        }
    }
    change
}

/// The header of the file and the hunk that starts at `new_start`. A line of a hunk starts with a space, a sign or a
/// backslash, so only a header starts with `@@`.
fn one_hunk(patch: &[u8], new_start: u32) -> Option<Vec<u8>> {
    let (mut header, mut hunk) = (Vec::new(), Vec::new());
    let mut chosen = None;
    for line in patch.split_inclusive(|byte| *byte == b'\n') {
        if let Some(found) = hunk_header(line.strip_suffix(b"\n").unwrap_or(line)) {
            chosen = Some(found.new_start == new_start);
        }
        match chosen {
            None => header.extend_from_slice(line),
            Some(true) => hunk.extend_from_slice(line),
            Some(false) => {}
        }
    }
    (!hunk.is_empty()).then(|| [header, hunk].concat())
}

/// The path after `+++ b/`, or after `--- a/` for a deleted file.
fn patch_path(patch: &[u8]) -> Option<String> {
    let lines = || patch.split(|byte| *byte == b'\n');
    let new = lines().find_map(|line| line.strip_prefix(b"+++ b/"));
    new.or_else(|| lines().find_map(|line| line.strip_prefix(b"--- a/"))).map(lossy)
}

/// A link is a file for Git.
fn is_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| !meta.is_dir())
}
