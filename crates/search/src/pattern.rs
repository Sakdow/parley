use crate::{Cancel, RepoRoot, parallel, walk};
use grep::matcher::{LineTerminator, Matcher};
use grep::regex::{RegexMatcher, RegexMatcherBuilder};
use grep::searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};
use ignore::overrides::{Override, OverrideBuilder};
use protocol::Grep;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A file with a longer line is data, not text. The search leaves it out.
const LONGEST_LINE: usize = 32 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("The pattern is not a valid regular expression. Correct it, or search for plain text.\n{0}")]
    Pattern(String),
    #[error("The pattern has a line break, but a search reads one line at a time. Remove the line break.")]
    LineBreak,
    #[error("The file filter \"{glob}\" is not valid: {cause}. Correct it.")]
    Glob { glob: String, cause: String },
}

/// A file to search. `root` is an index in the list of the repositories.
#[derive(Debug)]
pub(crate) struct File {
    pub root: usize,
    pub path: String,
}

pub(crate) fn matcher(query: &Grep) -> Result<RegexMatcher, Error> {
    if query.pattern.contains(['\n', '\r']) {
        return Err(Error::LineBreak);
    }
    RegexMatcherBuilder::new()
        .case_insensitive(!query.case)
        .word(query.word)
        .fixed_strings(!query.regex)
        .multi_line(true)
        .crlf(true)
        .build(&query.pattern)
        .map_err(|error| Error::Pattern(error.to_string()))
}

/// All the files of the repositories that the globs accept, in the order of the repositories and of the paths.
pub(crate) fn files(roots: &[RepoRoot], globs: &[String], cancel: &Cancel) -> Result<Vec<File>, Error> {
    let mut files = Vec::new();
    for (index, (_, root)) in roots.iter().enumerate() {
        let filter = filter(root, globs)?;
        let listings = walk::walk(root, "", cancel);
        let mut paths: Vec<String> = listings.into_iter().flat_map(|listing| listing.files).collect();
        paths.retain(|path| !filter.matched(path, false).is_ignore());
        paths.sort_unstable();
        files.extend(paths.into_iter().map(|path| File { root: index, path }));
    }
    Ok(files)
}

/// A glob that names a folder accepts all that is below it. A glob with `!` refuses, and it wins against the others.
fn filter(root: &Path, globs: &[String]) -> Result<Override, Error> {
    let mut builder = OverrideBuilder::new(root);
    let (refused, accepted): (Vec<&str>, Vec<&str>) =
        globs.iter().map(|glob| glob.trim()).partition(|glob| glob.starts_with('!'));
    for glob in accepted.into_iter().chain(refused) {
        let (sign, name) = glob.strip_prefix('!').map_or(("", glob), |name| ("!", name.trim()));
        let name = name.strip_prefix("./").unwrap_or(name).trim_end_matches('/');
        if name.is_empty() {
            continue;
        }
        let below = if name.contains('/') { "" } else { "**/" };
        for glob in [format!("{sign}{name}"), format!("{sign}{below}{name}/**")] {
            builder.add(&glob).map_err(|error| Error::Glob { glob, cause: error.to_string() })?;
        }
    }
    builder.build().map_err(|error| Error::Glob { glob: globs.join(" "), cause: error.to_string() })
}

/// Searches the files on several threads until `limit` results. `work` gives the results of one file, at most `limit`.
/// The same call on the same files gives the same results.
pub(crate) fn search<R: Send>(
    files: &[File],
    limit: usize,
    cancel: &Cancel,
    work: impl Fn(&mut Searcher, &File) -> Vec<R> + Sync,
) -> Vec<(usize, Vec<R>)> {
    let found = AtomicUsize::new(0);
    let mut all = parallel::map(
        files,
        || cancel.is_cancelled() || found.load(Ordering::Relaxed) >= limit,
        searcher,
        |searcher, file| {
            let results = work(searcher, file);
            found.fetch_add(results.len(), Ordering::Relaxed);
            (!results.is_empty()).then_some(results)
        },
    );
    let mut left = limit;
    for (_, results) in &mut all {
        results.truncate(left);
        left -= results.len();
    }
    all.retain(|(_, results)| !results.is_empty());
    all
}

pub(crate) fn searcher() -> Searcher {
    SearcherBuilder::new()
        .line_number(true)
        .line_terminator(LineTerminator::crlf())
        .binary_detection(BinaryDetection::quit(0))
        .heap_limit(Some(LONGEST_LINE))
        .build()
}

/// Calls `on_line` with the number, the offset in the file and the text of each line that matches, without its line
/// break. `on_line` returns `false` to stop.
pub(crate) struct Lines<F> {
    pub on_line: F,
    pub binary: bool,
}

impl<F: FnMut(u32, usize, &[u8]) -> bool> Lines<F> {
    pub fn new(on_line: F) -> Self {
        Self { on_line, binary: false }
    }
}

impl<F: FnMut(u32, usize, &[u8]) -> bool> Sink for Lines<F> {
    type Error = io::Error;

    fn matched(&mut self, _: &Searcher, found: &SinkMatch<'_>) -> io::Result<bool> {
        let line = found.bytes();
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let number = found.line_number().unwrap_or_default() as u32;
        Ok((self.on_line)(number, found.absolute_byte_offset() as usize, line))
    }

    fn binary_data(&mut self, _: &Searcher, _: u64) -> io::Result<bool> {
        self.binary = true;
        Ok(false)
    }
}

/// Gives columns from 1 in UTF-16 units for growing offsets of one line.
pub(crate) struct Columns<'a> {
    line: &'a [u8],
    offset: usize,
    column: u32,
}

impl<'a> Columns<'a> {
    pub fn new(line: &'a [u8]) -> Self {
        Self { line, offset: 0, column: 1 }
    }

    pub fn at(&mut self, offset: usize) -> u32 {
        let part = String::from_utf8_lossy(&self.line[self.offset..offset]);
        self.column += part.encode_utf16().count() as u32;
        self.offset = offset;
        self.column
    }
}

/// The offsets of the matches of a line. If all of them are empty, only the first one stays.
pub(crate) fn offsets(matcher: &RegexMatcher, line: &[u8], limit: usize) -> Vec<usize> {
    let (mut offsets, mut empty) = (Vec::new(), None);
    let _ = matcher.find_iter(line, |found| {
        if found.is_empty() {
            empty.get_or_insert(found.start());
        } else {
            offsets.push(found.start());
        }
        offsets.len() < limit
    });
    if offsets.is_empty() {
        offsets.extend(empty);
    }
    offsets
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(pattern: &str) -> Grep {
        Grep { repos: vec![], pattern: pattern.into(), regex: true, case: true, word: false, globs: vec![], limit: 10 }
    }

    fn found(query: &Grep, line: &str) -> Vec<usize> {
        offsets(&matcher(query).unwrap(), line.as_bytes(), 100)
    }

    #[test]
    fn options_of_the_pattern() {
        assert_eq!(found(&query("a.c"), "abc a.c Abc"), [0, 4]);
        assert_eq!(found(&Grep { regex: false, ..query("a.c") }, "abc a.c Abc"), [4]);
        assert_eq!(found(&Grep { case: false, ..query("abc") }, "abc a.c Abc"), [0, 8]);
        assert_eq!(found(&Grep { word: true, ..query("abc") }, "abcd abc _abc"), [5]);
        assert_eq!(found(&Grep { word: true, regex: false, ..query("$x") }, "a $x $xy"), [2]);
    }

    #[test]
    fn empty_matches_give_one_place() {
        assert_eq!(found(&query("^"), "abc"), [0]);
        assert_eq!(found(&query("x*"), "abxc"), [2]);
        assert_eq!(found(&query("$"), "abc"), [3]);
    }

    #[test]
    fn errors_say_what_to_do() {
        let error = matcher(&query("a(")).unwrap_err();
        assert!(matches!(error, Error::Pattern(_)) && error.to_string().contains("unclosed group"), "{error}");
        assert!(matches!(matcher(&query("a\nb")), Err(Error::LineBreak)));
        assert!(matches!(matcher(&query("a\\nb")), Err(Error::Pattern(_))));
        assert!(matcher(&Grep { regex: false, ..query("a(") }).is_ok());
        let error = filter(Path::new("/"), &["a[".into()]).unwrap_err();
        assert!(error.to_string().contains("\"a[\""), "{error}");
    }

    #[test]
    fn globs() {
        let accepts = |globs: &[&str], path: &str| {
            let globs: Vec<_> = globs.iter().map(|glob| glob.to_string()).collect();
            !filter(Path::new("/root"), &globs).unwrap().matched(path, false).is_ignore()
        };
        assert!(accepts(&[], "a/b.rs"));
        assert!(accepts(&["", " "], "a/b.rs"));
        assert!(accepts(&["*.rs"], "a/b.rs") && !accepts(&["*.rs"], "a/b.ts"));
        assert!(accepts(&["*.{rs,ts}"], "a/b.ts"));
        for folder in ["src", "src/", "./src", "src/**"] {
            assert!(accepts(&[folder], "src/a/b.rs") && !accepts(&[folder], "lib/a.rs"), "{folder}");
        }
        assert!(accepts(&["src"], "a/src/b.rs") && !accepts(&["/src"], "a/src/b.rs"));
        assert!(accepts(&["a/src"], "a/src/b.rs") && !accepts(&["a/src"], "b/a/src/b.rs"));
        for globs in [["*.rs", "!tests"], ["!tests", "*.rs"]] {
            assert!(accepts(&globs, "src/a.rs") && !accepts(&globs, "a/tests/a.rs"));
        }
        assert!(accepts(&["!*.lock"], "a.rs") && !accepts(&["!*.lock"], "a/b.lock"));
    }

    #[test]
    fn columns_count_utf16_units() {
        let line = "é日😀x".as_bytes();
        let mut columns = Columns::new(line);
        assert_eq!([0, 2, 5, 9, 10].map(|offset| columns.at(offset)), [1, 2, 3, 5, 6]);
    }
}
