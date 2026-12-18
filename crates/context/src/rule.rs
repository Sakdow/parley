//! A rule that the user accepts: its text, its diff, the files that it covers and the write.

use crate::{
    Globs, front,
    place::{normal, real},
    tree::Tree,
};
use protocol::{DiffLine, FileDiff, FileStatus, Hunk, ProposedRule, Repo};
use sha2::{Digest, Sha256};
use similar::{ChangeTag, TextDiff};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const EXAMPLES: usize = 5;
const CONTEXT_LINES: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum RuleError {
    #[error("The rule cannot go to {0}. Use a Markdown file in .claude/rules, or a CLAUDE.md file.")]
    BadPath(String),
    #[error("{0} already exists. Show its difference, then write again with its hash.")]
    Exists(PathBuf),
    #[error("{0} changed after the preview. Show the new difference, then write again.")]
    Changed(PathBuf),
    #[error("The app cannot write {path}. {source}")]
    Io { path: PathBuf, source: io::Error },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub diff: FileDiff,
    pub file: PathBuf,
    /// The hash to give to [`write`]. `None` if the file does not exist.
    pub base: Option<String>,
    /// The text that the file gets, with its front matter.
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Covered {
    pub count: u32,
    pub examples: Vec<String>,
}

/// The files of the repository that the patterns match.
#[tracing::instrument(skip_all, fields(globs = globs.len()))]
pub fn covered(repo: &Path, globs: &[String]) -> Covered {
    let globs = Globs::new(globs);
    let files: Vec<String> = Tree::read(repo, "").files.into_iter().filter(|file| globs.matches(file)).collect();
    Covered {
        count: u32::try_from(files.len()).unwrap_or(u32::MAX),
        examples: files.into_iter().take(EXAMPLES).collect(),
    }
}

/// The patterns of a rule text. An empty list means that the rule has no condition.
pub fn globs(text: &str) -> Vec<String> {
    front::parse(text).paths.unwrap_or_default()
}

/// The text of the file. A rule for one folder gets the `paths` field of this folder if it has none.
pub fn compose(rule: &ProposedRule) -> String {
    let text = format!("{}\n", rule.text.trim_end());
    let folder = rule.folder.trim_matches('/');
    let in_claude_md = !is_rule_file(&rule.path);
    if folder.is_empty() || in_claude_md || front::parse(&text).paths.is_some() {
        return text;
    }
    let paths = format!("paths:\n  - '{}/**/*'\n", escape(folder));
    match front::split(&text) {
        (Some(yaml), body) => format!("---\n{yaml}{paths}---\n{body}"),
        (None, body) => format!("---\n{paths}---\n\n{body}"),
    }
}

/// What [`write`] does, without the write.
pub fn preview(rule: &ProposedRule, repo: &Repo, home: &Path) -> Result<Preview, RuleError> {
    let (file, shown) = target(rule, repo, home)?;
    let old = read(&file)?;
    let text = compose(rule);
    let before = old.as_deref().map(String::from_utf8_lossy).unwrap_or_default();
    let status = if old.is_some() { FileStatus::Modified } else { FileStatus::Added };
    Ok(Preview { diff: diff(shown, status, &before, &text), base: old.map(|bytes| hash(&bytes)), file, text })
}

/// Writes the rule and gives the path. `base` is the hash of the file that the user saw. Without it, an existing file
/// stays as it is.
pub fn write(rule: &ProposedRule, repo: &Repo, home: &Path, base: Option<&str>) -> Result<PathBuf, RuleError> {
    let (file, _) = target(rule, repo, home)?;
    let failed = |source| RuleError::Io { path: file.clone(), source };
    let folder = file.parent().unwrap_or(home);
    fs::create_dir_all(folder).map_err(failed)?;
    let mut draft = tempfile::NamedTempFile::new_in(folder).map_err(failed)?;
    draft.write_all(compose(rule).as_bytes()).and_then(|()| draft.as_file().sync_all()).map_err(failed)?;
    let current = read(&file)?;
    match (&current, base) {
        (None, None) => {
            set_mode(draft.path(), None).map_err(failed)?;
            draft.persist_noclobber(&file).map_err(|e| match e.error.kind() {
                io::ErrorKind::AlreadyExists => RuleError::Exists(file.clone()),
                _ => failed(e.error),
            })?;
        }
        (Some(_), None) => return Err(RuleError::Exists(file)),
        (Some(bytes), Some(base)) if hash(bytes) == base => {
            set_mode(draft.path(), Some(&file)).map_err(failed)?;
            draft.persist(&file).map_err(|e| failed(e.error))?;
        }
        _ => return Err(RuleError::Changed(file)),
    }
    Ok(file)
}

pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The file to write, and its name for the reader. A link is followed, so the write changes its target.
fn target(rule: &ProposedRule, repo: &Repo, home: &Path) -> Result<(PathBuf, String), RuleError> {
    let bad = || RuleError::BadPath(rule.path.clone());
    let path = Path::new(&rule.path);
    let clean = Some(path).filter(|path| path.is_relative()).and_then(normal).ok_or_else(bad)?;
    let shown = clean.to_string_lossy().replace('\\', "/");
    let name = clean.file_name().map(|name| name.to_string_lossy().into_owned()).ok_or_else(bad)?;
    if shown.split('/').any(|part| part == ".git") || clean.extension().is_none_or(|ext| ext != "md") {
        return Err(bad());
    }
    let instructions = ["CLAUDE.md", "CLAUDE.local.md", "AGENTS.md"].contains(&name.as_str());
    if !instructions && !is_rule_file(&shown) {
        return Err(bad());
    }
    let file = real_target(&repo.path.join(&clean));
    let allowed = [real(&repo.path), real(home)].iter().any(|base| file.starts_with(base));
    if allowed { Ok((file, shown)) } else { Err(bad()) }
}

/// The path behind the links, also for a file that does not exist.
fn real_target(file: &Path) -> PathBuf {
    if file.exists() {
        return real(file);
    }
    let existing = file.ancestors().find(|folder| folder.exists());
    existing.and_then(|folder| Some(real(folder).join(file.strip_prefix(folder).ok()?))).unwrap_or(file.to_path_buf())
}

fn is_rule_file(path: &str) -> bool {
    path.starts_with(".claude/rules/") || path.contains("/.claude/rules/")
}

/// A folder name can hold characters that a pattern reads as a command.
fn escape(folder: &str) -> String {
    folder
        .chars()
        .flat_map(|c| match c {
            '[' | ']' | '*' => vec!['\\', c],
            '{' | '}' | ',' => vec!['?'],
            '\'' => vec!['\'', '\''],
            c => vec![c],
        })
        .collect()
}

fn read(file: &Path) -> Result<Option<Vec<u8>>, RuleError> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(RuleError::Io { path: file.to_path_buf(), source }),
    }
}

/// A temporary file is private. The rule gets the rights of the file that it replaces, or the usual ones.
#[cfg(unix)]
fn set_mode(draft: &Path, old: Option<&Path>) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let rights = match old {
        Some(old) => fs::metadata(old)?.permissions(),
        None => fs::Permissions::from_mode(0o644),
    };
    fs::set_permissions(draft, rights)
}

#[cfg(not(unix))]
fn set_mode(_: &Path, _: Option<&Path>) -> io::Result<()> {
    Ok(())
}

fn diff(path: String, status: FileStatus, old: &str, new: &str) -> FileDiff {
    let compared = TextDiff::from_lines(old, new);
    let mut hunks = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for group in compared.grouped_ops(CONTEXT_LINES) {
        let mut lines = Vec::new();
        for change in group.iter().flat_map(|op| compared.iter_changes(op)) {
            match change.tag() {
                ChangeTag::Insert => added += 1,
                ChangeTag::Delete => removed += 1,
                ChangeTag::Equal => {}
            }
            let number = |index: Option<usize>| index.map(|index| index as u32 + 1);
            let text = change.value().trim_end_matches(['\n', '\r']).to_string();
            lines.push(DiffLine { old: number(change.old_index()), new: number(change.new_index()), text });
        }
        let start = |pick: fn(&DiffLine) -> Option<u32>| lines.iter().find_map(pick).unwrap_or(0);
        hunks.push(Hunk { old_start: start(|l| l.old), new_start: start(|l| l.new), context: String::new(), lines });
    }
    FileDiff { path, old_path: None, status, added, removed, hunks, binary: false, cut: false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;
    use protocol::fixtures;

    fn rule(folder: &str, path: &str, text: &str) -> ProposedRule {
        ProposedRule {
            repo: "shop".into(),
            folder: folder.into(),
            path: path.into(),
            text: text.into(),
            reason: String::new(),
            covers: 0,
        }
    }

    fn setup() -> (Files, Repo, PathBuf) {
        let dir = Files::new(&[("repo/src/a.ts", ""), ("repo/src/b.ts", ""), ("repo/docs/a.md", "")]);
        let repo = fixtures::repo("shop", dir.join("repo"));
        let home = dir.join("home");
        (dir, repo, home)
    }

    #[test]
    fn a_rule_for_a_folder_gets_its_paths() {
        let text = compose(&rule("app/[id]", ".claude/rules/a.md", "# Title\n\nDo it.\n\n"));
        assert_eq!(text, "---\npaths:\n  - 'app/\\[id\\]/**/*'\n---\n\n# Title\n\nDo it.\n");
        assert!(Globs::new(&globs(&text)).matches("app/[id]/page.tsx"));
        assert!(!Globs::new(&globs(&text)).matches("app/i/page.tsx"));
        for folder in ["it's", "a{b,c}d", "x*y", "a b"] {
            let text = compose(&rule(folder, ".claude/rules/a.md", "x"));
            assert!(Globs::new(&globs(&text)).matches(&format!("{folder}/f.ts")), "{text}");
        }
    }

    #[test]
    fn a_text_that_has_paths_or_needs_none_stays() {
        let own = "---\npaths: \"*.ts\"\n---\nx\n";
        assert_eq!(compose(&rule("src", ".claude/rules/a.md", own)), own);
        assert_eq!(compose(&rule("", ".claude/rules/a.md", "x")), "x\n");
        assert_eq!(compose(&rule("src", "src/CLAUDE.md", "x")), "x\n");
        let with_title = compose(&rule("src", ".claude/rules/a.md", "---\ntitle: T\n---\nx"));
        assert_eq!(with_title, "---\ntitle: T\npaths:\n  - 'src/**/*'\n---\nx\n");
    }

    #[test]
    fn the_rule_goes_in_the_repository() {
        let (dir, repo, home) = setup();
        let new = rule("src", ".claude/rules/src.md", "x");
        assert_eq!(write(&new, &repo, &home, None).unwrap(), real(&dir.join("repo/.claude/rules/src.md")));
        assert_eq!(fs::read_to_string(dir.join("repo/.claude/rules/src.md")).unwrap(), compose(&new));
        assert!(!home.join(".claude").exists(), "nothing goes in the home folder");
    }

    #[test]
    fn an_existing_file_needs_the_hash_that_the_user_saw() {
        let (dir, repo, home) = setup();
        dir.write("repo/CLAUDE.md", "one\ntwo\nthree\n");
        let new = rule("", "CLAUDE.md", "one\n2\nthree");
        assert!(matches!(write(&new, &repo, &home, None), Err(RuleError::Exists(_))));
        let seen = preview(&new, &repo, &home).unwrap();
        dir.write("repo/CLAUDE.md", "changed\n");
        let changed = write(&new, &repo, &home, seen.base.as_deref());
        assert!(matches!(changed, Err(RuleError::Changed(_))));
        assert_eq!(fs::read_to_string(dir.join("repo/CLAUDE.md")).unwrap(), "changed\n");
        let seen = preview(&new, &repo, &home).unwrap();
        write(&new, &repo, &home, seen.base.as_deref()).unwrap();
        assert_eq!(fs::read_to_string(dir.join("repo/CLAUDE.md")).unwrap(), "one\n2\nthree\n");
        let lost = rule("", ".claude/rules/gone.md", "x");
        assert!(matches!(write(&lost, &repo, &home, Some("00")), Err(RuleError::Changed(_))));
    }

    #[test]
    fn the_preview_is_a_diff() {
        let (dir, repo, home) = setup();
        dir.write("repo/CLAUDE.md", "one\ntwo\nthree\n");
        let seen = preview(&rule("", "CLAUDE.md", "one\n2\nthree"), &repo, &home).unwrap();
        assert_eq!((seen.diff.status, seen.diff.added, seen.diff.removed), (FileStatus::Modified, 1, 1));
        let lines: Vec<_> = seen.diff.hunks[0].lines.iter().map(|l| (l.old, l.new, l.text.as_str())).collect();
        assert_eq!(
            lines,
            [(Some(1), Some(1), "one"), (Some(2), None, "two"), (None, Some(2), "2"), (Some(3), Some(3), "three")]
        );
        let fresh = preview(&rule("", ".claude/rules/a.md", "x\ny"), &repo, &home).unwrap();
        assert_eq!((fresh.diff.status, fresh.diff.added, fresh.base), (FileStatus::Added, 2, None));
        assert_eq!((fresh.diff.hunks[0].old_start, fresh.diff.hunks[0].new_start), (0, 1));
        assert!(!dir.join("repo/.claude/rules/a.md").exists());
    }

    #[test]
    fn a_path_that_is_not_a_rule_is_refused() {
        let (_dir, repo, home) = setup();
        for path in [
            "../other/CLAUDE.md",
            "/etc/CLAUDE.md",
            ".git/hooks/pre-commit",
            ".git/CLAUDE.md",
            "src/a.ts",
            "README.md",
            ".claude/settings.json",
            ".claude/rules/../../../x.md",
            ".claude/rules/a.sh",
            "",
        ] {
            let result = write(&rule("", path, "x"), &repo, &home, None);
            assert!(matches!(result, Err(RuleError::BadPath(_))), "{path}: {result:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link_and_cannot_leave_the_repository() {
        let (dir, repo, home) = setup();
        dir.write("repo/shared.md", "old");
        fs::create_dir_all(dir.join("repo/.claude/rules")).unwrap();
        fs::create_dir_all(dir.join("outside")).unwrap();
        std::os::unix::fs::symlink(dir.join("repo/shared.md"), dir.join("repo/.claude/rules/a.md")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("repo/.claude/rules/out")).unwrap();
        let new = rule("", ".claude/rules/a.md", "new");
        let seen = preview(&new, &repo, &home).unwrap();
        write(&new, &repo, &home, seen.base.as_deref()).unwrap();
        assert!(dir.join("repo/.claude/rules/a.md").is_symlink());
        assert_eq!(fs::read_to_string(dir.join("repo/shared.md")).unwrap(), "new\n");
        let out = write(&rule("", ".claude/rules/out/a.md", "x"), &repo, &home, None);
        assert!(matches!(out, Err(RuleError::BadPath(_))), "{out:?}");
    }

    #[test]
    fn covered_counts_and_gives_examples() {
        let (dir, ..) = setup();
        let found = covered(&dir.join("repo"), &["src/**/*.ts".into()]);
        assert_eq!(found, Covered { count: 2, examples: vec!["src/a.ts".into(), "src/b.ts".into()] });
        assert_eq!(covered(&dir.join("repo"), &[]).count, 3);
        assert_eq!(covered(&dir.join("repo"), &["*.rs".into()]), Covered::default());
    }
}
