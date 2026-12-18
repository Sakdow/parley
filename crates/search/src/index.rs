use crate::fuzzy::{Scorer, ranges};
use crate::walk::{self, GITIGNORE, Listing, Rules};
use crate::{Cancel, parallel};
use anyhow::{Result, ensure};
use protocol::{FoundFile, RepoId};
use std::cmp::{Ordering, Reverse};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// More than any score of the matcher for one word, so a match in the name is always before a match in the folder.
const IN_NAME: u32 = 1 << 16;
/// The last file that the user opened gains about two letters. Each older one gains less.
const RECENT: u32 = 40;
const RECENT_FILES: usize = 20;
/// The number of files that one thread takes at a time.
const PART: usize = 1_000;

/// The paths of a repository.
#[derive(Debug)]
pub struct FileIndex {
    repo: RepoId,
    root: PathBuf,
    /// In the order of the bytes of the paths.
    files: Vec<Entry>,
}

#[derive(Debug)]
struct Entry {
    path: Box<str>,
    /// Where the name of the file starts.
    name: u32,
    path_letters: u64,
    name_letters: u64,
}

impl Entry {
    fn new(path: String) -> Self {
        let name = path.rfind('/').map_or(0, |slash| slash + 1);
        Self {
            name: name as u32,
            path_letters: letters(&path),
            name_letters: letters(&path[name..]),
            path: path.into_boxed_str(),
        }
    }

    fn name(&self) -> &str {
        &self.path[self.name as usize..]
    }
}

impl FileIndex {
    /// Reads the folders of the repository.
    #[tracing::instrument(skip_all, fields(files))]
    pub fn read(repo: RepoId, root: &Path) -> Result<Self> {
        ensure!(
            root.is_dir(),
            "The folder {} does not exist. Remove the repository from the workspace, or put the folder back.",
            root.display()
        );
        let mut index = Self { repo, root: root.to_owned(), files: Vec::new() };
        index.read_all();
        tracing::Span::current().record("files", index.files.len());
        Ok(index)
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Reads again the paths of an [`Event`](crate::Event). A path can be a folder: all that is below it is then read
    /// again. The empty path is the root.
    #[tracing::instrument(skip_all, fields(paths = paths.len()))]
    pub fn update(&mut self, paths: &[String]) {
        let mut rules: HashMap<String, Option<Rules>> = HashMap::new();
        let (mut old, mut new) = (vec![false; self.files.len()], HashSet::new());
        for path in paths {
            let path = match walk::split(path) {
                (folder, GITIGNORE) => folder,
                _ => path.as_str(),
            };
            if path.is_empty() {
                return self.read_all();
            }
            let absolute = self.root.join(path);
            let known = self.find_path(path);
            if known.is_some() && absolute.is_file() {
                continue;
            }
            if let Some(position) = known {
                old[position] = true;
            }
            let start = self.files.partition_point(|file| &*file.path < format!("{path}/").as_str());
            let below = self.files[start..].iter().take_while(|file| walk::is_below(&file.path, path)).count();
            old[start..start + below].fill(true);

            if absolute.is_file() {
                let folder = walk::split(path).0;
                let rules = rules.entry(folder.to_owned()).or_insert_with(|| Rules::inside(&self.root, folder));
                if rules.as_ref().is_some_and(|rules| !rules.ignore(&absolute, false)) {
                    new.insert(path.to_owned());
                }
            } else if absolute.is_dir() && !absolute.is_symlink() {
                new.extend(walk::walk(&self.root, path, &Cancel::default()).into_iter().flat_map(names));
            }
        }
        if new.is_empty() && !old.contains(&true) {
            return;
        }
        let mut old = old.into_iter();
        self.files.retain(|_| !old.next().unwrap_or_default());
        self.files.extend(new.into_iter().map(Entry::new));
        self.sort();
    }

    /// The best files for some letters, best first. `recent` are the last files of the user, the newest first.
    pub fn find(&self, text: &str, recent: &[String], limit: usize) -> Vec<FoundFile> {
        let recent: Vec<_> = recent.iter().map(|path| (self.repo.clone(), path.clone())).collect();
        find_files(&[self], text, &recent, limit)
    }

    fn read_all(&mut self) {
        let listings = walk::walk(&self.root, "", &Cancel::default());
        self.files = listings.into_iter().flat_map(names).map(Entry::new).collect();
        self.sort();
    }

    fn sort(&mut self) {
        self.files.sort_by(|a, b| a.path.cmp(&b.path));
        self.files.dedup_by(|a, b| a.path == b.path);
    }

    fn find_path(&self, path: &str) -> Option<usize> {
        self.files.binary_search_by(|file| (*file.path).cmp(path)).ok()
    }
}

fn names(listing: Listing) -> impl Iterator<Item = String> {
    listing.files.into_iter().chain(listing.links)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Found<'a> {
    score: u32,
    index: usize,
    path: &'a str,
    name: &'a str,
}

impl Found<'_> {
    fn order(&self, other: &Self) -> Ordering {
        let key = |found: &Self| (Reverse(found.score), found.name.len(), found.path.len());
        key(self).cmp(&key(other)).then_with(|| self.path.cmp(other.path)).then(self.index.cmp(&other.index))
    }
}

/// The best files of several repositories. The rank of a file comes from these rules, the strongest first:
///
/// 1. A word of `text` in the name of the file, then a word in its folders.
/// 2. Consecutive letters and starts of words. A file of `recent` gains some points.
/// 3. A short name, then a short path.
///
/// An empty text gives the recent files, then the files with the shortest names.
#[tracing::instrument(skip_all, fields(files = indexes.iter().map(|index| index.len()).sum::<usize>()))]
pub fn find_files(indexes: &[&FileIndex], text: &str, recent: &[(RepoId, String)], limit: usize) -> Vec<FoundFile> {
    let mut scorer = Scorer::new(text);
    let words: Vec<u64> = scorer.words().iter().map(|word| letters(word)).collect();
    let bonus: Vec<(&Entry, u32)> = recent
        .iter()
        .take(RECENT_FILES)
        .zip((0..=RECENT).rev())
        .filter_map(|((repo, path), points)| {
            let files = indexes.iter().find(|index| index.repo == *repo)?;
            Some((&files.files[files.find_path(path)?], points))
        })
        .collect();
    let search = |letters: fn(&Entry) -> u64, score: fn(&mut Scorer, &[u64], &Entry) -> Option<u32>| {
        let can_match = |file: &Entry| words.iter().all(|word| letters(file) & word == *word);
        let files =
            indexes.iter().enumerate().flat_map(|(index, files)| files.files.iter().map(move |file| (index, file)));
        let files: Vec<(usize, &Entry)> = files.filter(|(_, file)| can_match(file)).collect();
        let parts: Vec<_> = files.chunks(PART).collect();
        let found = parallel::map(
            &parts,
            || false,
            || Scorer::new(text),
            |scorer, part| {
                let found = part.iter().filter_map(|(index, file)| {
                    let points =
                        bonus.iter().find(|(recent, _)| std::ptr::eq(*recent, *file)).map_or(0, |(_, points)| *points);
                    let score = score(scorer, &words, file)? + points;
                    Some(Found { score, index: *index, path: &file.path, name: file.name() })
                });
                Some(best(found.collect(), limit))
            },
        );
        best(found.into_iter().flat_map(|(_, found)| found).collect(), limit)
    };
    // The names are short to read, and a file with all the words in its name is before all the others.
    let mut found = search(|file| file.name_letters, score_of_name);
    if found.len() < limit {
        found = search(|file| file.path_letters, score_of_path);
    }
    found
        .into_iter()
        .map(|file| FoundFile {
            repo: indexes[file.index].repo.clone(),
            path: file.path.to_owned(),
            hits: hits(&mut scorer, &file),
        })
        .collect()
}

fn best(mut found: Vec<Found<'_>>, limit: usize) -> Vec<Found<'_>> {
    if found.len() > limit {
        found.select_nth_unstable_by(limit, Found::order);
        found.truncate(limit);
    }
    found.sort_unstable_by(Found::order);
    found
}

fn score_of_name(scorer: &mut Scorer, words: &[u64], file: &Entry) -> Option<u32> {
    (0..words.len()).map(|word| Some(IN_NAME + scorer.word(word, file.name())?)).sum()
}

fn score_of_path(scorer: &mut Scorer, words: &[u64], file: &Entry) -> Option<u32> {
    let mut each = |(word, letters): (usize, &u64)| {
        let in_name = if file.name_letters & letters == *letters { scorer.word(word, file.name()) } else { None };
        in_name.map(|score| IN_NAME + score).or_else(|| scorer.word(word, &file.path))
    };
    words.iter().enumerate().map(&mut each).sum()
}

fn hits(scorer: &mut Scorer, file: &Found<'_>) -> Vec<(u32, u32)> {
    let before = file.path[..file.path.len() - file.name.len()].chars().count() as u32;
    let mut chars = Vec::new();
    for word in 0..scorer.words().len() {
        let mut found = Vec::new();
        if scorer.word_hits(word, file.name, &mut found).is_some() {
            chars.extend(found.into_iter().map(|char| char + before));
        } else {
            found.clear();
            scorer.word_hits(word, file.path, &mut found);
            chars.append(&mut found);
        }
    }
    ranges(file.path, &mut chars)
}

/// One bit for each letter of a text. A text with a missing bit cannot match, and this is much faster than the matcher.
/// A letter outside ASCII can match an ASCII letter, so a text with one has all the bits.
fn letters(text: &str) -> u64 {
    text.bytes().fold(0, |all, byte| {
        all | match byte {
            b'a'..=b'z' => 1 << (byte - b'a'),
            b'A'..=b'Z' => 1 << (byte - b'A'),
            b'0'..=b'9' => 1 << (26 + byte - b'0'),
            b'/' => 1 << 36,
            b'.' => 1 << 37,
            b'_' => 1 << 38,
            b'-' => 1 << 39,
            128.. => u64::MAX,
            _ => 1 << 40,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(repo: &str, paths: &[&str]) -> FileIndex {
        let files = paths.iter().map(|path| Entry::new(path.to_string())).collect();
        let mut index = FileIndex { repo: repo.into(), root: "/missing".into(), files };
        index.sort();
        index
    }

    fn order(text: &str, paths: &[&str]) -> Vec<String> {
        index("r", paths).find(text, &[], 10).into_iter().map(|file| file.path).collect()
    }

    #[test]
    fn a_name_is_before_a_folder() {
        assert_eq!(order("user", &["user/list.ts", "src/superuser.ts"]), ["src/superuser.ts", "user/list.ts"]);
        assert_eq!(order("test", &["test/a.rs", "src/latest.rs"]), ["src/latest.rs", "test/a.rs"]);
    }

    #[test]
    fn consecutive_letters_starts_of_words_and_short_names_are_first() {
        assert_eq!(
            order("order", &["a/open_rd_ever.rs", "a/reorder.rs", "a/order_line.rs", "b/order.rs"]),
            ["b/order.rs", "a/order_line.rs", "a/reorder.rs", "a/open_rd_ever.rs"]
        );
        assert_eq!(order("fb", &["a/cfb.rs", "a/foo_bar.rs"]), ["a/foo_bar.rs", "a/cfb.rs"]);
        assert_eq!(order("UC", &["src/lucky.ts", "src/UserController.ts"]), ["src/UserController.ts", "src/lucky.ts"]);
        assert_eq!(order("main", &["a/b/main.rs", "a/main.rs", "main.rs"]), ["main.rs", "a/main.rs", "a/b/main.rs"]);
    }

    #[test]
    fn folders_and_several_words() {
        assert_eq!(order("api/user", &["api/user.ts", "web/user.ts"]), ["api/user.ts"]);
        assert_eq!(order("user api", &["web/user.ts", "api/user.ts"]), ["api/user.ts"]);
        assert_eq!(order("zzz", &["api/user.ts"]), [] as [&str; 0]);
    }

    #[test]
    fn recent_files_gain_some_places() {
        let index = index("r", &["a/index.ts", "b/index.ts", "c/index.ts", "index/other.ts"]);
        let find = |recent: &[&str]| -> Vec<String> {
            let recent: Vec<_> = recent.iter().map(|path| path.to_string()).collect();
            index.find("index", &recent, 10).into_iter().map(|file| file.path).collect()
        };
        assert_eq!(find(&["c/index.ts", "b/index.ts"])[..3], ["c/index.ts", "b/index.ts", "a/index.ts"]);
        assert_eq!(find(&["index/other.ts"])[3], "index/other.ts", "a name stays before a recent folder");
        assert_eq!(find(&["gone.ts"])[0], "a/index.ts");
    }

    #[test]
    fn an_empty_text_gives_the_recent_files_first() {
        let index = index("r", &["a.rs", "b/long_name.rs", "c/mm.rs"]);
        let found = index.find(" ", &["b/long_name.rs".into()], 2);
        assert_eq!(found.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(), ["b/long_name.rs", "a.rs"]);
        assert!(found[0].hits.is_empty());
    }

    #[test]
    fn several_repositories_share_one_rank() {
        let (one, two) = (index("one", &["src/parser.rs"]), index("two", &["parse.rs", "x.rs"]));
        let found = find_files(&[&one, &two], "parse", &[("one".into(), "src/parser.rs".into())], 10);
        let found: Vec<_> = found.iter().map(|file| (file.repo.as_str(), file.path.as_str())).collect();
        assert_eq!(found, [("one", "src/parser.rs"), ("two", "parse.rs")]);
    }

    #[test]
    fn hits_point_into_the_path() {
        let index = index("r", &["src/été/main_view.rs"]);
        let hits = |text: &str| index.find(text, &[], 1).remove(0).hits;
        let path = "src/été/main_view.rs";
        let name = path.find("main").unwrap() as u32;
        assert_eq!(hits("mv"), [(name, name + 1), (name + 5, name + 6)]);
        assert_eq!(hits("ete"), [(4, 9)]);
        assert_eq!(hits("src main"), [(0, 3), (name, name + 4)]);
    }

    #[test]
    fn the_limit_keeps_the_best() {
        let paths: Vec<String> = (0..200).map(|number| format!("src/item_{number}.rs")).collect();
        let index = index("r", &paths.iter().map(String::as_str).collect::<Vec<_>>());
        let all = index.find("item", &[], 500);
        assert_eq!((all.len(), index.find("item", &[], 0).len()), (200, 0));
        assert_eq!(index.find("item", &[], 7), all[..7]);
    }

    #[test]
    fn letters_never_refuse_a_match() {
        assert_eq!(letters("aA"), 1);
        assert_eq!(letters("é"), u64::MAX);
        assert_eq!(letters("a b") & letters("b"), letters("b"));
    }
}
