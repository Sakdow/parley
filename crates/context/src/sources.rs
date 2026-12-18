//! The instruction files that Claude Code reads: `CLAUDE.md`, `AGENTS.md` and rules, with their imports.

use crate::{
    front, markdown,
    place::{inside, real},
    settings::Settings,
    tree::Tree,
};
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use protocol::RuleReach;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

/// Claude Code follows this number of imports from one file to the next.
const MAX_HOPS: usize = 4;
const MAX_FOLDER_DEPTH: usize = 12;

/// Where a file applies, from the most general to the most specific.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Zone {
    Personal,
    /// The repository, or a folder above it.
    Repo,
    /// A folder of the repository.
    Folder(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Source {
    pub file: PathBuf,
    pub real: PathBuf,
    pub zone: Zone,
    /// The condition of the rule, as it is in the file. `None` if the rule has no condition.
    pub globs: Option<Vec<String>>,
    pub title: String,
    pub bytes: u32,
}

impl Source {
    pub fn reach(&self, repo: &str) -> RuleReach {
        let repo = repo.to_string();
        match (&self.zone, &self.globs) {
            (Zone::Personal, None) => RuleReach::Everywhere,
            (Zone::Personal, Some(globs)) => RuleReach::Paths { repo: String::new(), globs: globs.clone() },
            (Zone::Repo, None) => RuleReach::Repo { name: repo },
            (Zone::Repo, Some(globs)) => RuleReach::Paths { repo, globs: globs.clone() },
            (Zone::Folder(folder), None) => RuleReach::Paths { repo, globs: vec![format!("{folder}/**")] },
            (Zone::Folder(folder), Some(globs)) => {
                let globs = globs.iter().map(|glob| match glob.strip_prefix('/') {
                    Some(rest) => format!("{folder}/{rest}"),
                    None if glob.contains('/') => format!("{folder}/{glob}"),
                    None => format!("{folder}/**/{glob}"),
                });
                RuleReach::Paths { repo, globs: globs.collect() }
            }
        }
    }
}

/// Reads files once, in the order of Claude Code.
pub(crate) struct Reader<'a> {
    home: &'a Path,
    skip: GlobSet,
    seen: HashSet<PathBuf>,
    pub found: Vec<Source>,
}

impl<'a> Reader<'a> {
    pub fn new(home: &'a Path, settings: &Settings) -> Self {
        let mut skip = GlobSetBuilder::new();
        for glob in settings.list("claudeMdExcludes") {
            if let Ok(glob) = GlobBuilder::new(&glob).literal_separator(true).build() {
                skip.add(glob);
            }
        }
        Self { home, skip: skip.build().unwrap_or_else(|_| GlobSet::empty()), seen: HashSet::new(), found: Vec::new() }
    }

    pub fn personal(&mut self) {
        let claude = self.home.join(".claude");
        self.file(&claude.join("CLAUDE.md"), &Zone::Personal, 0);
        self.rules(&claude.join("rules"), &Zone::Personal);
    }

    /// The files of the repository and of the folders above it. `nested` are the folders of the repository.
    pub fn repo(&mut self, root: &Path, nested: &[String]) {
        let mut above: Vec<&Path> = root.ancestors().skip(1).filter(|folder| folder.parent().is_some()).collect();
        above.reverse();
        let agents = !above.iter().chain([&root]).any(|folder| has_claude_file(folder));
        for folder in above.into_iter().chain([root]) {
            self.folder(folder, &Zone::Repo, agents);
        }
        for folder in nested.iter().filter(|folder| !folder.is_empty()) {
            let path = root.join(folder);
            self.folder(&path, &Zone::Folder(folder.clone()), agents && !has_claude_file(&path));
        }
    }

    fn folder(&mut self, folder: &Path, zone: &Zone, agents: bool) {
        let claude = folder.join(".claude");
        let has_claude = claude.is_dir();
        self.file(&folder.join("CLAUDE.md"), zone, 0);
        if has_claude {
            self.file(&claude.join("CLAUDE.md"), zone, 0);
            self.rules(&claude.join("rules"), zone);
        }
        self.file(&folder.join("CLAUDE.local.md"), zone, 0);
        if agents {
            self.file(&folder.join("AGENTS.md"), zone, 0);
            if has_claude {
                self.file(&claude.join("AGENTS.md"), zone, 0);
            }
        }
    }

    fn rules(&mut self, folder: &Path, zone: &Zone) {
        for file in markdown_files(folder) {
            self.file(&file, zone, 0);
        }
    }

    fn file(&mut self, file: &Path, zone: &Zone, hops: usize) {
        let Ok((front, bytes)) = front::read(file) else { return };
        let real = real(file);
        if self.skip.is_match(file) || self.skip.is_match(&real) || !self.seen.insert(real.clone()) {
            return;
        }
        let stem = || file.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let globs = front.paths.filter(|globs| !crate::Globs::new(globs).always());
        let title = front.heading.unwrap_or_else(stem);
        self.found.push(Source { file: file.to_path_buf(), real, zone: zone.clone(), globs, title, bytes });
        if hops < MAX_HOPS {
            for import in fs::read_to_string(file).map(|text| imports(&text, file, self.home)).unwrap_or_default() {
                self.file(&import, zone, hops + 1);
            }
        }
    }
}

/// All that Claude Code reads for one repository, from the most general file to the most specific one.
pub(crate) fn of_repo(home: &Path, root: &Path, tree: &Tree) -> Vec<Source> {
    let mut reader = Reader::new(home, &Settings::read(home, Some(root)));
    reader.personal();
    reader.repo(root, &tree.folders);
    reader.found
}

fn has_claude_file(folder: &Path) -> bool {
    ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"].iter().any(|name| folder.join(name).is_file())
}

/// All the `.md` files of a folder, with the files behind its symbolic links.
pub(crate) fn markdown_files(folder: &Path) -> Vec<PathBuf> {
    fn visit(folder: &Path, depth: usize, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
        if depth > MAX_FOLDER_DEPTH || !seen.insert(real(folder)) {
            return;
        }
        let Ok(entries) = fs::read_dir(folder) else { return };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort_unstable();
        for path in paths {
            if path.is_dir() {
                visit(&path, depth + 1, seen, out);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                out.push(path);
            }
        }
    }
    let mut out = Vec::new();
    visit(folder, 0, &mut HashSet::new(), &mut out);
    out
}

/// The files behind the `@path` of a text.
pub(crate) fn imports(text: &str, file: &Path, home: &Path) -> Vec<PathBuf> {
    let prose = markdown::prose(front::split(text).1);
    let folder = file.parent().unwrap_or(Path::new("."));
    let mut out = Vec::new();
    for (at, _) in prose.match_indices('@') {
        if prose[..at].chars().next_back().is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let mut path = String::new();
        let mut chars = prose[at + 1..].chars().peekable();
        while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
            match c {
                '\\' => path.extend(chars.next()),
                c => path.push(c),
            }
        }
        let path = path.split('#').next().unwrap_or_default();
        let resolve = |path: &str| match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => folder.join(path),
        };
        let tries = [path, path.trim_end_matches(['.', ',', ':', ';', ')', '!', '?'])];
        out.extend(tries.iter().filter(|path| !path.is_empty()).map(|path| resolve(path)).find(|path| path.is_file()));
    }
    out
}

impl Source {
    /// Relative to the folder where the patterns of this rule start.
    pub fn local<'p>(&self, path: &'p str) -> Option<&'p str> {
        match &self.zone {
            Zone::Folder(folder) => path.strip_prefix(folder.as_str())?.strip_prefix('/'),
            _ => Some(path),
        }
    }

    pub fn in_repo(&self, root: &Path) -> Option<String> {
        inside(&self.file, root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Files;

    fn read(dir: &Files, repo: &str) -> Vec<String> {
        let (home, root) = (dir.join("home"), dir.join(repo));
        let found = of_repo(&home, &root, &Tree::read(&root, ""));
        found.iter().map(|source| inside(&source.file, dir.path()).unwrap()).collect()
    }

    #[test]
    fn from_the_most_general_to_the_most_specific() {
        let dir = Files::new(&[
            ("home/.claude/CLAUDE.md", "me"),
            ("home/.claude/rules/deep/a.md", "a"),
            ("home/.claude/rules/b.txt", "not a rule"),
            ("w/CLAUDE.md", "above"),
            ("w/repo/CLAUDE.md", "root"),
            ("w/repo/CLAUDE.local.md", "local"),
            ("w/repo/.claude/CLAUDE.md", "dot"),
            ("w/repo/.claude/rules/r.md", "---\npaths: \"*.ts\"\n---\n# R"),
            ("w/repo/.gitignore", "CLAUDE.local.md\n"),
            ("w/repo/sub/CLAUDE.md", "sub"),
            ("w/repo/sub/.claude/rules/s.md", "s"),
            ("w/repo/AGENTS.md", "not read"),
        ]);
        assert_eq!(
            read(&dir, "w/repo"),
            [
                "home/.claude/CLAUDE.md",
                "home/.claude/rules/deep/a.md",
                "w/CLAUDE.md",
                "w/repo/CLAUDE.md",
                "w/repo/.claude/CLAUDE.md",
                "w/repo/.claude/rules/r.md",
                "w/repo/CLAUDE.local.md",
                "w/repo/sub/CLAUDE.md",
                "w/repo/sub/.claude/rules/s.md",
            ]
        );
    }

    #[test]
    fn agents_file_only_without_a_claude_file() {
        let dir = Files::new(&[
            ("w/repo/AGENTS.md", "root"),
            ("w/repo/one/AGENTS.md", "one"),
            ("w/repo/two/AGENTS.md", "two"),
            ("w/repo/two/CLAUDE.md", "two"),
        ]);
        assert_eq!(read(&dir, "w/repo"), ["w/repo/AGENTS.md", "w/repo/one/AGENTS.md", "w/repo/two/CLAUDE.md"]);
    }

    #[test]
    fn imports_outside_of_code_up_to_four_hops() {
        let dir = Files::new(&[
            ("home/.claude/mine.md", "mine"),
            (
                "repo/CLAUDE.md",
                "See @docs/1.md, `@docs/no.md` and me@docs/no.md.\n```\n@docs/no.md\n```\n@~/.claude/mine.md",
            ),
            ("repo/docs/no.md", ""),
            ("repo/docs/1.md", "@2.md @../CLAUDE.md @missing.md"),
            ("repo/docs/2.md", "@./with\\ space.md"),
            ("repo/docs/with space.md", "(text)\n@4.md"),
            ("repo/docs/4.md", "@5.md"),
            ("repo/docs/5.md", "too far"),
        ]);
        assert_eq!(
            read(&dir, "repo"),
            [
                "repo/CLAUDE.md",
                "repo/docs/1.md",
                "repo/docs/2.md",
                "repo/docs/with space.md",
                "repo/docs/4.md",
                "home/.claude/mine.md"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_and_read_once() {
        let dir = Files::new(&[("shared/one.md", "1"), ("shared/two.md", "2"), ("repo/CLAUDE.md", "x")]);
        fs::create_dir_all(dir.join("repo/.claude/rules")).unwrap();
        std::os::unix::fs::symlink(dir.join("shared"), dir.join("repo/.claude/rules/shared")).unwrap();
        std::os::unix::fs::symlink(dir.join("shared"), dir.join("shared/loop")).unwrap();
        std::os::unix::fs::symlink(dir.join("shared/one.md"), dir.join("repo/.claude/rules/zero.md")).unwrap();
        std::os::unix::fs::symlink("CLAUDE.md", dir.join("repo/AGENTS.md")).unwrap();
        assert_eq!(
            read(&dir, "repo"),
            ["repo/CLAUDE.md", "repo/.claude/rules/shared/one.md", "repo/.claude/rules/shared/two.md"]
        );
    }

    #[test]
    fn the_settings_can_exclude_files() {
        let dir = Files::new(&[
            ("home/.claude/settings.json", r#"{"claudeMdExcludes":["**/other/CLAUDE.md"]}"#),
            ("repo/CLAUDE.md", "x"),
            ("repo/other/CLAUDE.md", "y"),
        ]);
        assert_eq!(read(&dir, "repo"), ["repo/CLAUDE.md"]);
    }

    #[test]
    fn reach_of_a_nested_rule_starts_at_its_folder() {
        let source = |zone, globs: Option<&[&str]>| Source {
            file: "x".into(),
            real: "x".into(),
            zone,
            globs: globs.map(|globs| globs.iter().map(|glob| glob.to_string()).collect()),
            title: String::new(),
            bytes: 0,
        };
        let reach = source(Zone::Folder("sub".into()), Some(&["*.py", "/a.py", "b/*.py"])).reach("r");
        let globs = ["sub/**/*.py", "sub/a.py", "sub/b/*.py"].map(String::from).to_vec();
        assert_eq!(reach, RuleReach::Paths { repo: "r".into(), globs });
        assert_eq!(source(Zone::Personal, None).reach("r"), RuleReach::Everywhere);
        assert_eq!(source(Zone::Repo, None).reach("r"), RuleReach::Repo { name: "r".into() });
    }
}
