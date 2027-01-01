//! A false disk for one repository, and a false language server that reads it.

use crate::diff;
use protocol::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const TREE: &str = include_str!("../assets/tree.txt");
const CHANGES: &str = include_str!("../assets/changes.diff");
/// The real folder of the images: a window loads an image from its path.
pub const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/assets");
const TEXTS: [(&str, &str); 11] = [
    ("search/db.ts", include_str!("../assets/db.ts")),
    ("search/db.test.ts", include_str!("../assets/db.test.ts")),
    ("search/operations.ts", include_str!("../assets/operations.ts")),
    ("search/ingest.ts", include_str!("../assets/ingest.ts")),
    ("search/flow.svg", include_str!("../assets/flow.svg")),
    ("search/flow.mmd", include_str!("../assets/flow.mmd")),
    ("search/README.md", include_str!("../assets/search.md")),
    ("README.md", include_str!("../assets/readme.md")),
    ("CLAUDE.md", include_str!("../assets/rules.md")),
    (".claude/rules/songs.md", "A song plays in the page, never in a new tab.\n"),
    ("package.json", "{\n  \"name\": \"nodes\",\n  \"scripts\": {\n    \"test\": \"vitest run\"\n  }\n}\n"),
];
const IMAGE: &str = "search/pipeline.png";
const IMAGE_SIZE: (u32, u32) = (2400, 1400);
/// The hash of the only image that the engine keeps for a tool.
pub const OUTPUT_IMAGE: &str = "blob_pipeline";
const BROKEN: &str = "search/broken.png";
/// The number of lines of the long file.
const LONG: usize = 20_000;

/// The files that the last commit does not have.
const CHANGED: [&str; 3] = ["search/db.ts", "search/page.ts", "search/operations.ts"];

pub struct Disk {
    /// The text of the files that have one.
    texts: BTreeMap<String, String>,
    files: BTreeSet<String>,
    /// The folders that the user made. The others come from the files.
    folders: BTreeSet<String>,
    trash: Vec<Removed>,
}

/// An entry of the trash, with what it had inside.
struct Removed {
    path: String,
    texts: BTreeMap<String, String>,
    files: BTreeSet<String>,
    folders: BTreeSet<String>,
}

fn is_inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The word under a place, and where it starts.
fn word_at(line: &str, column: u32) -> Option<(usize, &str)> {
    let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$';
    let at = (column.max(1) as usize - 1).min(line.len());
    let bytes = line.as_bytes();
    let start = bytes[..at].iter().rposition(|byte| !is_word(*byte)).map_or(0, |index| index + 1);
    let end = bytes[at..].iter().position(|byte| !is_word(*byte)).map_or(bytes.len(), |index| at + index);
    (start < end).then(|| (start, &line[start..end]))
}

/// The columns of a word in a line, from 0.
fn uses<'a>(line: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    line.match_indices(word)
        .filter(move |(at, _)| {
            word_at(line, *at as u32 + 1).is_some_and(|(start, found)| start == *at && found == word)
        })
        .map(|(at, _)| at)
}

fn declares(line: &str, word: &str) -> bool {
    ["function ", "const ", "interface ", "type ", "class ", "let "]
        .iter()
        .any(|kind| line.contains(&format!("{kind}{word}")) && uses(line, word).next().is_some())
}

fn hash(text: &str) -> String {
    let hash = text
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

impl Default for Disk {
    fn default() -> Self {
        let mut texts: BTreeMap<String, String> =
            TEXTS.iter().map(|(path, text)| ((*path).to_string(), (*text).to_string())).collect();
        for path in TREE.lines().filter(|path| path.ends_with(".ts")) {
            texts.entry(path.into()).or_insert_with(|| text_of(path));
        }
        let files = TREE.lines().map(String::from).collect();
        Self { texts, files, folders: BTreeSet::new(), trash: Vec::new() }
    }
}

impl Disk {
    pub fn file(&self, repo: RepoId, path: String) -> Result<FileText, Refusal> {
        if path.ends_with(".sql") {
            return Err(Refusal::new(RefusalCode::TooLarge, "14 Mo"));
        }
        let image = image(&path);
        let binary = path.ends_with(".png") || path.ends_with(".bin");
        let text = match self.texts.get(&path) {
            Some(text) => text.clone(),
            None if binary => String::new(),
            None if self.files.contains(&path) => format!("# {path}\n"),
            None => return Err(Refusal::new(RefusalCode::NotFound, format!("{path} does not exist"))),
        };
        let first = diff::parse(CHANGES).into_iter().find(|file| file.path == path);
        let changed = changed(&text, first.as_ref());
        Ok(FileText { repo, hash: hash(&text), changed, text, binary, image, path })
    }

    /// The file of the last commit, without the changes of the working copy.
    pub fn committed(&self, repo: RepoId, path: String) -> Result<FileText, Refusal> {
        let mut file = Self::default().file(repo, path)?;
        if let Some(change) = diff::parse(CHANGES).into_iter().find(|change| change.path == file.path) {
            file.text = before(&file.text, &change);
        }
        file.hash = hash(&file.text);
        file.changed.clear();
        Ok(file)
    }

    pub fn write(&mut self, path: &str, text: &str, base: &str) -> Result<(), Refusal> {
        let known = self.texts.get(path).map(|text| hash(text)).unwrap_or_default();
        if known != base {
            return Err(Refusal::new(RefusalCode::Changed, format!("{path} changed on the disk")));
        }
        self.put(path, text);
        Ok(())
    }

    pub fn put(&mut self, path: &str, text: &str) {
        if self.texts.insert(path.into(), text.into()).is_none() {
            self.files.insert(path.into());
        }
    }

    fn has(&self, path: &str) -> bool {
        self.files.iter().chain(&self.folders).chain(self.texts.keys()).any(|known| is_inside(known, path))
    }

    fn free(&self, path: &str) -> Result<(), Refusal> {
        if self.has(path) {
            return Err(Refusal::new(RefusalCode::WrongState, format!("{path} exists already")));
        }
        Ok(())
    }

    pub fn create_folder(&mut self, path: &str) -> Result<(), Refusal> {
        self.free(path)?;
        self.folders.insert(path.into());
        Ok(())
    }

    pub fn rename(&mut self, from: &str, to: &str) -> Result<(), Refusal> {
        self.free(to)?;
        let new = |path: &String| match path.strip_prefix(from) {
            Some(rest) if is_inside(path, from) => format!("{to}{rest}"),
            _ => path.clone(),
        };
        self.files = self.files.iter().map(new).collect();
        self.folders = self.folders.iter().map(new).collect();
        self.texts = std::mem::take(&mut self.texts).into_iter().map(|(path, text)| (new(&path), text)).collect();
        Ok(())
    }

    pub fn remove(&mut self, path: &str) {
        self.trash.push(Removed {
            path: path.into(),
            files: self.files.extract_if(.., |known| is_inside(known, path)).collect(),
            folders: self.folders.extract_if(.., |known| is_inside(known, path)).collect(),
            texts: self.texts.extract_if(.., |known, _| is_inside(known, path)).collect(),
        });
    }

    pub fn restore(&mut self, path: &str) -> Result<(), Refusal> {
        self.free(path)?;
        let at = self.trash.iter().rposition(|removed| removed.path == path);
        let at = at.ok_or_else(|| Refusal::new(RefusalCode::NotFound, format!("{path} is not in the trash")))?;
        let removed = self.trash.remove(at);
        self.files.extend(removed.files);
        self.folders.extend(removed.folders);
        self.texts.extend(removed.texts);
        Ok(())
    }

    pub fn tree(&self, folder: &str) -> Vec<TreeEntry> {
        let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
        let below = self.files.iter().filter_map(|path| path.strip_prefix(&prefix));
        let made = self.folders.iter().filter_map(|path| path.strip_prefix(&prefix)).filter(|rest| !rest.is_empty());
        let made = made.map(|rest| rest.split('/').next().unwrap_or(rest));
        let folders: BTreeSet<&str> =
            below.clone().filter_map(|rest| Some(rest.split_once('/')?.0)).chain(made).collect();
        let entry = |name: &str, dir: bool| {
            let path = format!("{prefix}{name}");
            TreeEntry {
                name: name.into(),
                dir,
                ignored: false,
                rule: (path == "search").then_some(RuleMark::Waiting),
                changed: CHANGED.iter().any(|known| *known == path || (dir && is_inside(known, &path))),
                path,
            }
        };
        let files = below.filter(|rest| !rest.contains('/')).map(|name| entry(name, false));
        folders.iter().map(|name| entry(name, true)).chain(files).collect()
    }

    pub fn find(&self, text: &str) -> Vec<FoundFile> {
        let wanted = text.to_lowercase();
        let files = self.files.iter().filter_map(|path| {
            let at = path.to_lowercase().find(&wanted)? as u32;
            let hits = vec![(at, at + wanted.len() as u32)];
            Some(FoundFile { repo: "repo_nodes".into(), path: path.clone(), hits })
        });
        files.take(12).collect()
    }

    pub fn replace(&mut self, path: &str, old: &str, new: &str) {
        if let Some(text) = self.texts.get_mut(path) {
            *text = text.replacen(old, new, 1);
        }
    }

    pub fn apply(&mut self, edits: &[TextEdit]) -> Vec<String> {
        let paths: BTreeSet<String> = edits.iter().map(|edit| edit.path.clone()).collect();
        for path in &paths {
            let Some(text) = self.texts.get_mut(path) else { continue };
            let mut here: Vec<&TextEdit> = edits.iter().filter(|edit| edit.path == *path).collect();
            here.sort_by_key(|edit| std::cmp::Reverse(edit.from));
            for edit in here {
                let (from, to) = (offset(text, edit.from), offset(text, edit.to));
                text.replace_range(from..to, &edit.text);
            }
        }
        paths.into_iter().collect()
    }

    pub fn text(&self, path: &str) -> Option<&str> {
        self.texts.get(path).map(String::as_str)
    }

    pub fn texts(&self) -> impl Iterator<Item = (&str, &str)> {
        self.texts.iter().map(|(path, text)| (path.as_str(), text.as_str()))
    }

    fn lines(&self) -> impl Iterator<Item = (&str, u32, &str)> {
        let files = self.texts.iter().filter(|(path, _)| !path.starts_with("fixtures/"));
        files.flat_map(|(path, text)| (1..).zip(text.lines()).map(move |(line, text)| (path.as_str(), line, text)))
    }

    fn word(&self, at: &Place) -> Option<&str> {
        let line = self.texts.get(&at.path)?.lines().nth(at.line as usize - 1)?;
        word_at(line, at.column).map(|(_, word)| word)
    }

    fn places(&self, repo: &RepoId, word: &str, keep: impl Fn(&str) -> bool) -> Vec<Place> {
        let lines = self.lines().filter(|(_, _, text)| keep(text));
        let places = lines.flat_map(|(path, line, text)| {
            uses(text, word).map(move |column| Place {
                repo: repo.clone(),
                path: path.into(),
                line,
                column: column as u32 + 1,
                text: text.trim().into(),
            })
        });
        places.collect()
    }

    pub fn references(&self, at: &Place) -> Vec<Place> {
        self.word(at).map(|word| self.places(&at.repo, word, |_| true)).unwrap_or_default()
    }

    pub fn definition(&self, at: &Place) -> Vec<Place> {
        let Some(word) = self.word(at) else { return Vec::new() };
        self.places(&at.repo, word, |text| declares(text, word)).into_iter().take(1).collect()
    }

    pub fn hover(&self, at: &Place) -> Option<HoverCard> {
        let place = self.definition(at).pop()?;
        let text = self.texts.get(&place.path)?;
        let mut signature = String::new();
        for line in text.lines().skip(place.line as usize - 1).take(8) {
            signature.push_str(line.trim_start_matches("export "));
            if line.ends_with('{') || line.ends_with(';') {
                break;
            }
            signature.push('\n');
        }
        let before = text.lines().nth((place.line as usize).checked_sub(2)?).unwrap_or_default();
        let comment = before.trim_start_matches("/**").trim_start_matches("//").trim_end_matches("*/").trim();
        let is_comment = before.starts_with('/');
        Some(HoverCard {
            signature: signature.trim_end_matches([' ', '{', ';']).into(),
            text: if is_comment { comment.into() } else { String::new() },
        })
    }

    pub fn rename_word(&self, at: &Place, name: &str) -> Vec<TextEdit> {
        let Some(word) = self.word(at) else { return Vec::new() };
        let places = self.places(&at.repo, word, |_| true).into_iter();
        places
            .map(|place| TextEdit {
                from: (place.line, place.column),
                to: (place.line, place.column + word.len() as u32),
                path: place.path,
                text: name.into(),
            })
            .collect()
    }

    pub fn completions(&self, at: &Place, text: &str) -> Vec<Completion> {
        let line = text.lines().nth(at.line as usize - 1).unwrap_or_default();
        let start = word_at(line, at.column).map_or("", |(_, word)| word).to_lowercase();
        let mut names = BTreeMap::new();
        for (_, _, line) in self.lines() {
            let Some((before, after)) = line.split_once("function ") else { continue };
            let Some((_, name)) = word_at(after, 1) else { continue };
            if before.starts_with("export") && name.to_lowercase().starts_with(&start) {
                let detail = after.strip_prefix(name).unwrap_or_default().trim_end_matches([' ', '{']);
                names.insert(name.to_string(), detail.to_string());
            }
        }
        let item = |(label, detail): (String, String)| Completion {
            insert: label.clone(),
            label,
            detail,
            kind: "function".into(),
        };
        names.into_iter().map(item).collect()
    }

    /// Two rules: a type `any`, and a function that has no declaration.
    pub fn problems(&self, repo: &RepoId, path: &str) -> Vec<Problem> {
        let Some(text) = self.texts.get(path).filter(|_| !path.starts_with("fixtures/")) else { return Vec::new() };
        let mut problems = Vec::new();
        let mut add = |line: usize, text: &str, column: usize, word: &str, level: Level, source: &str, what: String| {
            let place = Place {
                repo: repo.clone(),
                path: path.into(),
                line: line as u32 + 1,
                column: column as u32 + 1,
                text: text.trim().into(),
            };
            let end_column = (column + word.len()) as u32 + 1;
            let end_line = place.line;
            problems.push(Problem { place, end_line, end_column, level, text: what, source: source.into() });
        };
        for (index, line) in text.lines().enumerate() {
            if let Some(at) = line.find(": any") {
                let what = "Unexpected any. Specify a different type.".to_string();
                add(index, line, at + 2, "any", Level::Warning, "eslint", what);
            }
            for word in ["fetchPageText", "rebuildPages"] {
                for at in uses(line, word) {
                    let what = format!("Cannot find name '{word}'. Did you mean '{}'?", known_name(word));
                    add(index, line, at, word, Level::Error, "ts", what);
                }
            }
        }
        problems
    }

    pub fn fixes(&self, problem: &Problem) -> Vec<Fix> {
        let place = &problem.place;
        let edit = |text: &str| TextEdit {
            path: place.path.clone(),
            from: (place.line, place.column),
            to: (problem.end_line, problem.end_column),
            text: text.into(),
        };
        if problem.source == "eslint" {
            return vec![Fix { title: "Use unknown instead".into(), edits: vec![edit("unknown")] }];
        }
        let word = self.word(place).map(known_name).unwrap_or_default();
        vec![Fix { title: format!("Change spelling to '{word}'"), edits: vec![edit(word)] }]
    }

    pub fn tests(&self, path: &str) -> Vec<TestCase> {
        let Some(text) = self.texts.get(path).filter(|_| path.contains(".test.")) else { return Vec::new() };
        let cases = text.lines().zip(1..).filter_map(|(line, number)| {
            let name = line.trim().strip_prefix("it('")?.split("', ").next()?;
            Some(TestCase {
                name: name.into(),
                path: path.into(),
                line: number,
                command: ["npx", "vitest", "run", path, "-t", name].map(String::from).into(),
                cwd: ".".into(),
            })
        });
        cases.collect()
    }

    pub fn blame(&self, path: &str) -> Vec<BlameLine> {
        let Some(text) = self.texts.get(path) else { return Vec::new() };
        let fresh = diff::parse(CHANGES).into_iter().find(|file| file.path == path);
        let fresh = changed(text, fresh.as_ref());
        let kept = (1..=text.lines().count() as u32).filter(|line| !fresh.iter().any(|(a, b)| (a..=b).contains(&line)));
        let line = |line: u32| {
            let (sha, author, days, summary) = match line / 24 % 3 {
                0 => ("a41c9d2", "robin", 41, "feat(search): first version"),
                1 => ("77b0e15", "you", 12, "feat(search): find the columns of the table"),
                _ => ("c93f508", "camille", 5, "fix(search): keep the order of the parts"),
            };
            let at = Timestamp(crate::NOW.0 - days * 86_400_000);
            BlameLine { line, sha: sha.into(), author: author.into(), at, summary: summary.into() }
        };
        kept.map(line).collect()
    }

    /// Puts a space after each comma and removes the spaces at the end of the lines.
    pub fn format(path: &str, text: &str) -> Vec<TextEdit> {
        let lines = text.lines().zip(1..).filter(|(line, _)| line.trim_end() != *line);
        lines
            .map(|(line, number)| TextEdit {
                path: path.into(),
                from: (number, line.trim_end().len() as u32 + 1),
                to: (number, line.len() as u32 + 1),
                text: String::new(),
            })
            .collect()
    }
}

pub fn output_image(hash: &str) -> Option<ImageInfo> {
    image(IMAGE).filter(|_| hash == OUTPUT_IMAGE)
}

fn image(path: &str) -> Option<ImageInfo> {
    let asset = |name: &str| Path::new(ASSETS).join(name);
    let (kind, shown, size) = match path {
        IMAGE => (ImageKind::Png, asset("pipeline.png"), Some(IMAGE_SIZE)),
        BROKEN => (ImageKind::Png, asset("rules.md"), None),
        _ if path.ends_with(".svg") => (ImageKind::Svg, asset("flow.svg"), None),
        _ => return None,
    };
    let bytes = shown.metadata().map(|meta| meta.len()).unwrap_or_default();
    Some(ImageInfo { kind, shown, size, bytes })
}

fn known_name(word: &str) -> &'static str {
    if word.starts_with("fetch") { "fetchPagesText" } else { "rebuildPage" }
}

fn offset(text: &str, (line, column): (u32, u32)) -> usize {
    let start: usize = text.split_inclusive('\n').take(line as usize - 1).map(str::len).sum();
    (start + column as usize - 1).min(text.len())
}

/// The lines that the last commit does not have: those of the diff that the text still has.
fn before(text: &str, change: &FileDiff) -> String {
    let mut lines: Vec<&str> = text.lines().collect();
    for hunk in change.hunks.iter().rev() {
        let count = hunk.lines.iter().filter(|line| line.new.is_some()).count();
        let start = (hunk.new_start as usize).saturating_sub(1).min(lines.len());
        let end = (start + count).min(lines.len());
        lines.splice(start..end, hunk.lines.iter().filter(|line| line.old.is_some()).map(|line| line.text.as_str()));
    }
    lines.iter().flat_map(|line| [*line, "\n"]).collect()
}

fn changed(text: &str, diff: Option<&FileDiff>) -> Vec<(u32, u32)> {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    let lines: Vec<&str> = text.lines().collect();
    let added = diff.into_iter().flat_map(|file| &file.hunks).flat_map(|hunk| &hunk.lines);
    for line in added.filter(|line| line.kind() == LineKind::Added) {
        let Some(new) = line.new.filter(|new| lines.get(*new as usize - 1).is_some_and(|text| *text == line.text))
        else {
            continue;
        };
        match ranges.last_mut() {
            Some((_, end)) if *end + 1 == new => *end = new,
            _ => ranges.push((new, new)),
        }
    }
    ranges
}

/// The new lines of a file of the diff, the long file, or a file with one function.
fn text_of(path: &str) -> String {
    if path == "fixtures/pages.ts" {
        let line = |index: usize| match index % 5 {
            0 => format!("export const page{index} = {{"),
            1 => format!("  id: '{index}',"),
            2 => format!("  text: 'Part {} of the page, then the next one',", index / 5),
            3 => format!("  parts: [{}, {}, {}],", index % 7, index % 11, index % 13),
            _ => "};".into(),
        };
        return (0..LONG).map(|index| line(index) + "\n").collect();
    }
    let file = diff::parse(CHANGES).into_iter().find(|file| file.path == path && file.status == FileStatus::Added);
    let lines = file.into_iter().flat_map(|file| file.hunks).flat_map(|hunk| hunk.lines);
    let text: String = lines.map(|line| line.text + "\n").collect();
    if !text.is_empty() {
        return text;
    }
    let name = path.rsplit('/').next().unwrap_or(path).split('.').next().unwrap_or(path);
    format!("/** The entry of `{path}`. */\nexport function {name}(): string {{\n  return '{name}';\n}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str, line: u32, column: u32) -> Place {
        Place { repo: "repo_nodes".into(), path: path.into(), line, column, text: String::new() }
    }

    #[test]
    fn the_last_commit_does_not_have_the_changes() {
        let disk = Disk::default();
        let file = |rev: &str| match rev {
            "HEAD" => disk.committed("repo_nodes".into(), "search/db.ts".into()).unwrap(),
            _ => disk.file("repo_nodes".into(), "search/db.ts".into()).unwrap(),
        };
        let (old, now) = (file("HEAD"), file(""));
        let change = diff::parse(CHANGES).into_iter().find(|change| change.path == "search/db.ts").unwrap();
        assert_eq!(
            old.text.lines().count() + change.added as usize,
            now.text.lines().count() + change.removed as usize
        );
        let of = |line: &DiffLine| line.old.zip(Some(line.text.clone()));
        for (at, text) in change.hunks.iter().flat_map(|hunk| &hunk.lines).filter_map(of) {
            assert_eq!(old.text.lines().nth(at as usize - 1), Some(text.as_str()));
        }
    }

    #[test]
    fn the_file_and_the_diff_agree() {
        let disk = Disk::default();
        for diff in diff::parse(CHANGES) {
            let file = disk.file("repo_nodes".into(), diff.path.clone()).unwrap();
            let lines: Vec<&str> = file.text.lines().collect();
            for line in diff.hunks.iter().flat_map(|hunk| &hunk.lines) {
                if let Some(new) = line.new {
                    assert_eq!(lines[new as usize - 1], line.text, "{} line {new}", diff.path);
                }
            }
        }
    }

    #[test]
    fn a_word_has_a_definition_and_references() {
        let disk = Disk::default();
        let place = at("search/db.ts", 133, 18);
        assert_eq!(disk.word(&place), Some("rebuildPage"));
        assert_eq!(disk.definition(&place)[0].path, "search/page.ts");
        assert!(disk.references(&place).len() >= 3);
        assert!(disk.hover(&place).unwrap().signature.starts_with("function rebuildPage(parts"));
    }

    #[test]
    fn a_write_needs_the_text_that_the_user_read() {
        let mut disk = Disk::default();
        let file = disk.file("repo_nodes".into(), "search/page.ts".into()).unwrap();
        assert!(disk.write("search/page.ts", "new", &file.hash).is_ok());
        assert_eq!(disk.write("search/page.ts", "newer", &file.hash).unwrap_err().code, RefusalCode::Changed);
    }

    #[test]
    fn a_rename_changes_all_the_files() {
        let mut disk = Disk::default();
        let edits = disk.rename_word(&at("search/db.ts", 133, 18), "joinParts");
        let paths = disk.apply(&edits);
        assert!(paths.len() >= 2);
        assert!(disk.texts["search/db.ts"].contains("out.set(id, joinParts(texts));"));
        assert!(disk.texts["search/page.ts"].contains("export function joinParts(parts"));
    }

    #[test]
    fn the_tree_follows_the_changes_of_the_user() {
        let mut disk = Disk::default();
        let names = |disk: &Disk, folder: &str| disk.tree(folder).into_iter().map(|e| e.name).collect::<Vec<_>>();
        disk.create_folder("notes").unwrap();
        disk.write("notes/first.md", "One\n", "").unwrap();
        assert_eq!(names(&disk, "notes"), ["first.md"]);
        assert_eq!(disk.create_folder("notes").unwrap_err().code, RefusalCode::WrongState);
        disk.rename("notes", "texts").unwrap();
        assert!(!names(&disk, "").contains(&"notes".to_string()));
        assert_eq!(disk.file("repo_nodes".into(), "texts/first.md".into()).unwrap().text, "One\n");
        disk.remove("texts");
        assert!(!names(&disk, "").contains(&"texts".to_string()));
        disk.restore("texts").unwrap();
        assert_eq!(names(&disk, "texts"), ["first.md"]);
        assert_eq!(disk.restore("texts").unwrap_err().code, RefusalCode::WrongState);
    }
}
